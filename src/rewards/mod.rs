//! Wallet authentication and Rewards API.
use crate::{
    Address, Error, ErrorKind, NetworkConfig, Result,
    trading::signing::Signer,
    transport::{Gateway, decode_data},
};

use serde::Deserialize;
use serde_json::{Value, json};

pub mod types;

#[derive(Clone)]
pub struct RewardsClient(Gateway);

#[derive(Clone, Copy)]
pub enum RewardQuery<'a> {
    LotteryMeta,
    LotteryFeed,
    Treasures,
    Boxes,
    BoxSignParams,
    Job(&'a str),
    Jobs,
    DrawEntries,
    Ledger,
    LotteryHistory,
    Pfps,
    PointsSummary,
    PointsWeekList,
    PointsWeekInfo,
    VolumeWeights,
    CybereatorConfig,
    CybereatorProfile(u64),
}

#[derive(Clone, Copy)]
pub enum RewardAction {
    OpenTreasure,
    OpenBox,
    MergeBox,
}

impl RewardAction {
    pub fn path(self) -> &'static [&'static str] {
        match self {
            Self::OpenTreasure => &["api", "v1", "lottery", "treasure", "open"],
            Self::OpenBox => &["api", "v1", "lottery", "box", "open"],
            Self::MergeBox => &["api", "v1", "lottery", "box", "merge"],
        }
    }
}

impl RewardsClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        config.mainnet_only("Rewards")?;
        Ok(Self(Gateway::new(config)?))
    }

    pub fn with_http_client(config: NetworkConfig, http: reqwest::Client) -> Result<Self> {
        config.mainnet_only("Rewards")?;
        Ok(Self(Gateway::with_client(config, http)))
    }

    pub async fn challenge(&self, owner: Address) -> Result<String> {
        let body = json!({"address":owner,"type":"sign_in"});
        let request = self.0.post(&["api", "v1", "auth", "nonce"], &body)?;
        let result = self.reward_data(request, None).await?;
        let message = result["message"].as_str().ok_or_else(|| {
            Error::new(
                ErrorKind::DecodeFailed,
                "wallet challenge is missing message",
            )
        })?;
        if !valid_challenge(message) {
            return Err(Error::new(
                ErrorKind::DecodeFailed,
                "invalid wallet challenge message",
            ));
        }
        Ok(message.to_owned())
    }

    pub async fn sign_in(&self, signer: &(impl Signer + Sync)) -> Result<String> {
        self.sign_in_with_review(signer, |_| Ok(())).await
    }

    /// Review the exact challenge bytes before requesting a wallet signature.
    pub async fn sign_in_with_review<F>(
        &self,
        signer: &(impl Signer + Sync),
        review: F,
    ) -> Result<String>
    where
        F: FnOnce(&str) -> Result<()>,
    {
        let address = signer.address();
        let message = self.challenge(address).await?;
        review(&message)?;
        let signature = signer
            .sign_message(message.as_bytes())
            .await
            .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot sign wallet challenge"))?;
        self.verify_challenge(address, &message, &signature.to_string())
            .await
    }

    /// Exchange an externally signed wallet challenge for an access token.
    pub async fn verify_challenge(
        &self,
        address: Address,
        message: &str,
        signature: &str,
    ) -> Result<String> {
        if !valid_challenge(message) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid wallet challenge message",
            ));
        }
        let body = json!({"address":address,"type":"sign_in","message":message,"signature":signature,"autoSign":false});
        let request = self.0.post(&["api", "v1", "auth", "verify"], &body)?;
        let result = self.reward_data(request, None).await?;
        result["accessToken"]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::DecodeFailed,
                    "wallet response is missing access token",
                )
            })
    }

    pub async fn query(
        &self,
        kind: RewardQuery<'_>,
        query: &[(&str, &str)],
        token: Option<&str>,
    ) -> Result<Value> {
        use RewardQuery::*;
        let token_id;
        let (route, public, raw): (&[&str], _, _) = match kind {
            LotteryMeta => (&["lottery", "meta"], true, false),
            LotteryFeed => (&["lottery", "feed"], true, false),
            Treasures => (&["lottery", "treasures"], false, false),
            Boxes => (&["lottery", "boxes"], false, false),
            BoxSignParams => (&["lottery", "box", "sign-params"], false, false),
            Job(id) => (&["lottery", "job", id], false, false),
            Jobs => (&["lottery", "jobs"], false, false),
            DrawEntries => (&["lottery", "draw", "entries"], false, false),
            Ledger => (&["lottery", "ledger"], false, false),
            LotteryHistory => (&["lottery", "history"], false, false),
            Pfps => (&["lottery", "pfps"], false, false),
            PointsSummary => (&["sopoints", "summary"], false, false),
            PointsWeekList => (&["sopoints", "week", "list"], false, false),
            PointsWeekInfo => (&["sopoints", "week", "info"], true, false),
            VolumeWeights => (&["sopoints", "volume-weights"], true, false),
            CybereatorConfig => (&["cybereator", "config"], true, true),
            CybereatorProfile(id) => {
                token_id = id.to_string();
                (&["cybereator", "profile", &token_id], true, true)
            }
        };
        let mut path = vec!["api", "v1"];
        path.extend_from_slice(route);
        let mut request = self.0.get(&path, &query)?;
        if !public {
            request = request.bearer_auth(require_token(token)?);
        }
        if raw {
            return self.0.envelope(request, None).await;
        }
        self.reward_data(request, None).await
    }

    /// Decode a Rewards response into a caller-defined model using the same authentication and route.
    pub async fn query_as<T: serde::de::DeserializeOwned>(
        &self,
        kind: RewardQuery<'_>,
        query: &[(&str, &str)],
        token: Option<&str>,
    ) -> Result<T> {
        decode_data(self.query(kind, query, token).await?)
    }

    pub async fn points_week(&self) -> Result<types::PointsWeek> {
        self.query_as(RewardQuery::PointsWeekInfo, &[], None).await
    }

    pub async fn volume_weights(&self) -> Result<types::VolumeWeights> {
        self.query_as(RewardQuery::VolumeWeights, &[], None).await
    }

    pub async fn lottery_metadata(&self) -> Result<types::LotteryMetadata> {
        self.query_as(RewardQuery::LotteryMeta, &[], None).await
    }

    pub async fn lottery_feed(&self, query: &[(&str, &str)]) -> Result<types::LotteryFeed> {
        self.query_as(RewardQuery::LotteryFeed, query, None).await
    }

    pub async fn treasures(&self, token: &str) -> Result<types::Treasures> {
        self.query_as(RewardQuery::Treasures, &[], Some(token))
            .await
    }

    pub async fn box_inventory(
        &self,
        query: &[(&str, &str)],
        token: &str,
    ) -> Result<types::BoxInventory> {
        self.query_as(RewardQuery::Boxes, query, Some(token)).await
    }

    pub async fn box_sign_params(&self, token: &str, action: &str) -> Result<types::BoxSignParams> {
        self.query_as(
            RewardQuery::BoxSignParams,
            &[("action", action)],
            Some(token),
        )
        .await
    }

    pub async fn lottery_job(&self, token: &str, id: &str) -> Result<types::LotteryJob> {
        self.query_as(RewardQuery::Job(id), &[], Some(token)).await
    }

    pub async fn lottery_jobs(
        &self,
        query: &[(&str, &str)],
        token: &str,
    ) -> Result<types::LotteryJobs> {
        self.query_as(RewardQuery::Jobs, query, Some(token)).await
    }

    pub async fn draw_entries(
        &self,
        query: &[(&str, &str)],
        token: &str,
    ) -> Result<types::DrawEntries> {
        self.query_as(RewardQuery::DrawEntries, query, Some(token))
            .await
    }

    pub async fn ledger(
        &self,
        query: &[(&str, &str)],
        token: &str,
    ) -> Result<types::LotteryLedger> {
        self.query_as(RewardQuery::Ledger, query, Some(token)).await
    }

    pub async fn lottery_history(
        &self,
        query: &[(&str, &str)],
        token: &str,
    ) -> Result<types::LotteryHistory> {
        self.query_as(RewardQuery::LotteryHistory, query, Some(token))
            .await
    }

    pub async fn pfp_inventory(&self, token: &str) -> Result<types::PfpInventory> {
        self.query_as(RewardQuery::Pfps, &[], Some(token)).await
    }

    pub async fn points_summary(&self, token: &str) -> Result<types::PointsSummary> {
        self.query_as(RewardQuery::PointsSummary, &[], Some(token))
            .await
    }

    pub async fn points_week_performance(
        &self,
        token: &str,
    ) -> Result<Vec<types::PointsWeekPerformance>> {
        self.query_as(RewardQuery::PointsWeekList, &[], Some(token))
            .await
    }

    pub async fn cybereator_config(&self) -> Result<types::CybereatorConfig> {
        self.query_as(RewardQuery::CybereatorConfig, &[], None)
            .await
    }

    pub async fn cybereator_profile(&self, token_id: u64) -> Result<types::CybereatorProfile> {
        self.query_as(RewardQuery::CybereatorProfile(token_id), &[], None)
            .await
    }

    /// Submit a lottery action and decode the returned job. Continue to use the job ID for status.
    pub async fn execute_job(
        &self,
        action: RewardAction,
        body: &Value,
        token: &str,
    ) -> Result<types::LotteryJob> {
        let (_, job) = self.submit_job(action, body, token).await?;
        Ok(job)
    }

    pub async fn execute(&self, action: RewardAction, body: &Value, token: &str) -> Result<Value> {
        let (data, _) = self.submit_job(action, body, token).await?;
        Ok(data)
    }

    async fn submit_job(
        &self,
        action: RewardAction,
        body: &Value,
        token: &str,
    ) -> Result<(Value, types::LotteryJob)> {
        let reference = lottery_reference(action, body);
        let request = self
            .0
            .post(action.path(), body)?
            .bearer_auth(require_token(Some(token))?);
        let data = self.reward_data(request, Some(&reference)).await?;
        let job = types::LotteryJob::deserialize(&data).map_err(|err| {
            let lookup = data["jobId"]
                .as_u64()
                .map(|id| id.to_string())
                .unwrap_or(reference);
            Error::new(
                ErrorKind::SubmissionUnknown,
                format!("invalid Rewards job receipt: {err}"),
            )
            .with_reference(lookup)
        })?;
        Ok((data, job))
    }

    async fn reward_data(
        &self,
        request: reqwest::RequestBuilder,
        reference: Option<&str>,
    ) -> Result<Value> {
        let mut response = self.0.envelope(request, reference).await?;
        match response["code"].as_i64() {
            Some(0) => Ok(response
                .get_mut("data")
                .map(Value::take)
                .unwrap_or(Value::Null)),
            Some(code) => {
                let message = response["msg"]
                    .as_str()
                    .or(response["error"].as_str())
                    .or(response["message"].as_str())
                    .unwrap_or("request rejected");
                let error = Error::new(
                    ErrorKind::BusinessRejected,
                    format!("rewards code {code}: {message}"),
                );
                Err(if let Some(reference) = reference {
                    error.with_reference(reference)
                } else {
                    error
                })
            }
            None => Err(match reference {
                Some(reference) => Error::new(
                    ErrorKind::SubmissionUnknown,
                    "invalid Rewards write response",
                )
                .with_reference(reference),
                None => Error::new(ErrorKind::DecodeFailed, "Rewards response is missing code"),
            }),
        }
    }
}

fn valid_challenge(message: &str) -> bool {
    message.len() <= 8192
        && !message.trim().is_empty()
        && !message
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

fn lottery_reference(action: RewardAction, body: &Value) -> String {
    format!(
        "local:{}",
        alloy::primitives::keccak256(format!("{}:{body}", action.path().join("/")))
    )
}

fn require_token(token: Option<&str>) -> Result<&str> {
    token.filter(|token| !token.is_empty()).ok_or_else(|| {
        Error::new(
            ErrorKind::MissingConfiguration,
            "Rewards wallet access token is required",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::valid_challenge;
    #[test]
    fn challenge_hygiene_preserves_whitespace_and_limits_bytes() {
        assert!(valid_challenge("sign\r\n\tmessage "));
        assert!(valid_challenge(&"é".repeat(4096)));
        for invalid in [
            "",
            "   ",
            "sign\0message",
            "sign\u{1b}message",
            &"é".repeat(4097),
        ] {
            assert!(!valid_challenge(invalid));
        }
    }
}
