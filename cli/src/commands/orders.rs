use super::{invalid, wallet};

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Address, Decimal, Error, ErrorKind, Market, Result,
    trading::{
        AccountQuery, HistoryQuery, Submission, TradingClient,
        signing::{
            CancelRequest, OrderKind, OrderReference, OrderRequest, PreparedAction, Side,
            TimeInForce, prepare_revoke_key,
        },
    },
};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Order {
    /// Submit or preview a Spot or Perps order.
    Place {
        symbol: String,
        #[arg(long)]
        account_id: u64,
        #[arg(long)]
        client_id: String,
        #[arg(long, value_enum)]
        side: OrderSide,
        #[arg(long, value_enum, default_value = "limit")]
        order_type: Type,
        /// Limit price or optional IOC market order protection price.
        #[arg(long, value_parser = super::parse_strict_decimal)]
        price: Option<Decimal>,
        #[arg(long, value_parser = super::parse_strict_decimal)]
        quantity: Option<Decimal>,
        #[arg(long, value_parser = super::parse_strict_decimal)]
        funds: Option<Decimal>,
        #[arg(long, value_enum)]
        time_in_force: Option<Tif>,
        #[arg(long)]
        reduce_only: bool,
        /// Use the direct single-order endpoint (Spot only).
        #[arg(long)]
        direct: bool,
        #[command(flatten)]
        auth: Write,
    },
    /// Search open orders and recent order history for a reference.
    Get {
        symbol: String,
        #[arg(long)]
        owner: Address,
        #[arg(long)]
        account_id: u64,
        #[command(flatten)]
        target: Target,
    },
    /// Cancel or preview cancellation of a specific order.
    Cancel {
        symbol: String,
        #[arg(long)]
        owner: Option<Address>,
        #[arg(long)]
        account_id: u64,
        /// Unique cancellation request ID, required for Spot.
        #[arg(long)]
        cancel_id: Option<String>,
        /// Use the direct single-order endpoint (Spot only).
        #[arg(long)]
        direct: bool,
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        auth: Write,
    },
}

#[derive(Args)]
pub struct Target {
    #[arg(
        long,
        required_unless_present = "client_id",
        conflicts_with = "client_id"
    )]
    order_id: Option<u64>,
    #[arg(long, required_unless_present = "order_id")]
    client_id: Option<String>,
}

impl Target {
    fn reference(self) -> OrderReference {
        match self.order_id {
            Some(id) => OrderReference::Id(id),
            None => {
                OrderReference::ClientId(self.client_id.expect("clap requires an order reference"))
            }
        }
    }
}

#[derive(Args)]
pub struct Write {
    /// Show the prepared action without signing or submitting.
    #[arg(long)]
    dry_run: bool,
    /// Foundry keystore name or encrypted wallet file path.
    #[arg(long, required_unless_present = "dry_run")]
    keystore: Option<PathBuf>,
    /// Name of the registered API key. Omit when using the account owner signer.
    #[arg(long)]
    api_key_name: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum MarketArg {
    Spot,
    Perps,
}

impl From<MarketArg> for Market {
    fn from(market: MarketArg) -> Self {
        match market {
            MarketArg::Spot => Market::Spot,
            MarketArg::Perps => Market::Perps,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum OrderSide {
    Buy,
    Sell,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Type {
    Limit,
    Market,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Tif {
    Gtc,
    Ioc,
    PostOnly,
}

impl From<Tif> for TimeInForce {
    fn from(tif: Tif) -> Self {
        match tif {
            Tif::Gtc => TimeInForce::Gtc,
            Tif::Ioc => TimeInForce::Ioc,
            Tif::PostOnly => TimeInForce::PostOnly,
        }
    }
}

pub async fn run(client: &TradingClient, market: Market, command: Order) -> Result<Value> {
    let network = client.config().network();
    match command {
        Order::Place {
            symbol,
            account_id,
            client_id,
            side,
            order_type,
            price,
            quantity,
            funds,
            time_in_force,
            reduce_only,
            direct,
            auth,
        } => {
            if direct && market != Market::Spot {
                return Err(invalid("--direct is only supported for Spot orders"));
            }
            let order = match (order_type, price, quantity, funds, time_in_force) {
                (Type::Limit, Some(price), Some(quantity), None, tif) => OrderKind::Limit {
                    price,
                    quantity,
                    time_in_force: tif.unwrap_or(Tif::Gtc).into(),
                },
                (Type::Market, None, Some(quantity), None, None | Some(Tif::Ioc)) => {
                    OrderKind::MarketQuantity { quantity }
                }
                (Type::Market, None, None, Some(funds), None | Some(Tif::Ioc)) => {
                    OrderKind::MarketFunds { funds }
                }
                (Type::Market, Some(price), Some(quantity), None, None | Some(Tif::Ioc)) => {
                    OrderKind::MarketQuantityWithProtection { quantity, price }
                }
                (Type::Market, Some(price), None, Some(funds), None | Some(Tif::Ioc)) => {
                    OrderKind::MarketFundsWithProtection { funds, price }
                }
                _ => {
                    return Err(invalid(
                        "limit orders need price and quantity. IOC market orders need either quantity or funds and accept an optional --price for protection",
                    ));
                }
            };
            let symbol = client.resolve_symbol(market, &symbol).await?;
            let side = match side {
                OrderSide::Buy => Side::Buy,
                OrderSide::Sell => Side::Sell,
            };
            let request = OrderRequest {
                account_id,
                client_order_id: client_id,
                side,
                order,
                reduce_only,
            };
            let action = request.prepare(network, market, &symbol)?;
            let action = if direct {
                action.into_spot_single()?
            } else {
                action
            };
            submit_or_preview(client, &action, auth).await
        }
        Order::Get {
            symbol,
            owner,
            account_id,
            target,
        } => {
            let target = target.reference();
            target.validate_lookup()?;
            let resolved = client.resolve_symbol(market, &symbol).await?;
            let order = client
                .find_order(market, owner, account_id, &resolved.name, &target)
                .await?;
            Ok(json!({
                "status": if order.is_some() { "found" } else { "not_found_in_open_or_recent_history" },
                "reference":target.value(), "order":order
            }))
        }
        Order::Cancel {
            symbol,
            owner,
            account_id,
            cancel_id,
            direct,
            target,
            auth,
        } => {
            if direct && market != Market::Spot {
                return Err(invalid("--direct is only supported for Spot orders"));
            }
            let symbol = client.resolve_symbol(market, &symbol).await?;
            let target = target.reference();
            let request = CancelRequest {
                account_id,
                cancel_id,
                target: target.clone(),
            };
            let action = request.prepare(network, market, &symbol)?;
            let action = if direct {
                action.into_spot_single()?
            } else {
                action
            };
            let preview = auth.dry_run;
            let mut result = submit_or_preview(client, &action, auth).await?;
            if preview && let Some(owner) = owner {
                let order = client
                    .find_order(market, owner, account_id, &symbol.name, &target)
                    .await?;
                if let Some(order) = order {
                    result["last_known_order_status"] = order["status"].clone();
                    if let (Some(total), Some(filled)) = (
                        order_quantity(&order, "origQty")?,
                        order_quantity(&order, "executedQty")?,
                    ) && total > Decimal::ZERO
                        && total >= filled
                    {
                        result["remaining_quantity"] =
                            json!(total.checked_sub(filled).ok_or_else(|| {
                                Error::new(
                                    ErrorKind::DecodeFailed,
                                    "remaining quantity exceeds decimal range",
                                )
                            })?);
                        result["quantity_unit"] = json!(symbol.base_coin);
                    }
                }
            }
            Ok(result)
        }
    }
}

fn order_quantity(order: &Value, key: &str) -> Result<Option<Decimal>> {
    order
        .get(key)
        .map(|value| {
            value
                .as_str()
                .and_then(|s| Decimal::from_str_exact(s).ok())
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::DecodeFailed,
                        format!("order {key} must be an exact decimal string"),
                    )
                })
        })
        .transpose()
}

#[derive(Subcommand)]
pub enum ApiKey {
    /// Query registrations in both markets.
    Registered {
        owner: Address,
        #[arg(long)]
        account_id: Option<u64>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Register a public signing address in one market or both markets.
    Register {
        owner: Address,
        name: String,
        public_key: Address,
        #[arg(long)]
        account_id: u64,
        #[arg(long, default_value_t = 0)]
        expires_at: u64,
        #[arg(long, conflicts_with = "builder_id")]
        permissions: Option<u64>,
        #[arg(long, requires = "builder_fee")]
        builder_id: Option<u64>,
        #[arg(long, requires = "builder_id")]
        builder_fee: Option<u64>,
        #[arg(long, value_enum)]
        market: Option<MarketArg>,
        #[command(flatten)]
        auth: Write,
    },
    /// Approve or clear a builder fee in both markets.
    ApproveBuilder {
        owner: Address,
        builder_id: u64,
        max_fee_rate: u64,
        #[arg(long)]
        account_id: u64,
        #[command(flatten)]
        auth: Write,
    },
    /// List the named signing keys for an account.
    List {
        #[arg(value_enum)]
        market: MarketArg,
        owner: Address,
        #[arg(long)]
        account_id: Option<u64>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Revoke a named key in one market or both markets using its owner signer.
    Revoke {
        #[arg(value_enum)]
        market: RevokeMarket,
        name: String,
        #[arg(long)]
        account_id: u64,
        #[command(flatten)]
        auth: Write,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RevokeMarket {
    Spot,
    Perps,
    Both,
}

pub async fn api_key(client: TradingClient, action: ApiKey) -> Result<Value> {
    match action {
        ApiKey::Registered {
            owner,
            account_id,
            name,
        } => {
            let account = account_id.map(|id| id.to_string());
            let query: Vec<_> = [("accountID", account.as_deref()), ("name", name.as_deref())]
                .into_iter()
                .filter_map(|(key, value)| value.map(|value| (key, value)))
                .collect();
            client.registered_keys_json(owner, &query).await
        }
        ApiKey::Register {
            owner,
            name,
            public_key,
            account_id,
            expires_at,
            permissions,
            builder_id,
            builder_fee,
            market,
            auth,
        } => {
            use sodex_sdk::trading::authorization::{
                Authorization, BuilderApproval, KeyPolicy, RegisterKey,
            };
            let policy = if let Some(permissions) = permissions {
                KeyPolicy::DisabledPermissions(permissions)
            } else if let Some((id, fee)) = builder_id.zip(builder_fee) {
                KeyPolicy::Builder(BuilderApproval { id, fee })
            } else {
                KeyPolicy::Standard
            };
            let key = RegisterKey {
                account_id,
                name,
                public_key,
                expires_at,
                policy,
            };
            authorize(&client, owner, Authorization::Register(key), market, auth).await
        }
        ApiKey::ApproveBuilder {
            owner,
            builder_id,
            max_fee_rate,
            account_id,
            auth,
        } => {
            use sodex_sdk::trading::authorization::{Authorization, BuilderApproval};
            authorize(
                &client,
                owner,
                Authorization::Builder {
                    account_id,
                    approval: BuilderApproval {
                        id: builder_id,
                        fee: max_fee_rate,
                    },
                },
                None,
                auth,
            )
            .await
        }
        ApiKey::List {
            market,
            owner,
            account_id,
            name,
        } => {
            client
                .api_keys_json(market.into(), owner, account_id, name.as_deref())
                .await
        }
        ApiKey::Revoke {
            market,
            name,
            account_id,
            auth,
        } => {
            if auth.api_key_name.is_some() {
                return Err(invalid(
                    "revocation requires the master wallet; omit the API key name",
                ));
            }
            let market = match market {
                RevokeMarket::Spot => Market::Spot,
                RevokeMarket::Perps => Market::Perps,
                RevokeMarket::Both => return revoke_both(&client, account_id, &name, auth).await,
            };
            let prepared =
                prepare_revoke_key(client.config().network(), market, account_id, &name)?;
            submit_or_preview(&client, &prepared, auth).await
        }
    }
}

async fn revoke_both(
    client: &TradingClient,
    account_id: u64,
    name: &str,
    auth: Write,
) -> Result<Value> {
    if auth.dry_run {
        let network = client.config().network();
        let spot = prepare_revoke_key(network, Market::Spot, account_id, name)?;
        let perps = prepare_revoke_key(network, Market::Perps, account_id, name)?;
        return Ok(json!({"status":"preview", "spot":spot.preview(), "perps":perps.preview()}));
    }
    let path = auth
        .keystore
        .as_deref()
        .ok_or_else(|| invalid("a master keystore is required"))?;
    let signer = wallet::load(path)?;
    let outcomes = client
        .trader(account_id, &signer)
        .revoke_api_key_both(name)
        .await;
    Ok(dual_revocation_json(outcomes))
}

fn dual_revocation_json(outcomes: sodex_sdk::trading::trader::DualRevocation) -> Value {
    let status = match (&outcomes.spot, &outcomes.perps) {
        (Ok(_), Ok(_)) => "submitted",
        (Err(spot), Err(perps)) => {
            if spot.kind == ErrorKind::SubmissionUnknown
                || perps.kind == ErrorKind::SubmissionUnknown
            {
                "unknown"
            } else {
                "rejected"
            }
        }
        _ => "partial",
    };
    let item = |market: Market, outcome: Result<Submission>| match outcome {
        Ok(submission) => {
            json!({"market":market, "status":submission.status, "submission":submission})
        }
        Err(error) => {
            let status = if error.kind == ErrorKind::SubmissionUnknown {
                "unknown"
            } else {
                "rejected"
            };
            json!({"market":market, "status":status, "error":error})
        }
    };
    json!({
        "status":status,
        "items":[item(Market::Spot, outcomes.spot), item(Market::Perps, outcomes.perps)]
    })
}

pub async fn check_account(
    client: TradingClient,
    market: Market,
    owner: Address,
    account_id: u64,
    keystore: Option<PathBuf>,
    api_key_name: Option<String>,
) -> Result<Value> {
    if account_id == 0 {
        return Err(invalid("--account-id must be positive"));
    }
    let query = HistoryQuery {
        account_id: Some(account_id),
        ..Default::default()
    };
    let state = client
        .account_json(market, owner, AccountQuery::State, &query)
        .await?;
    if state["aid"].as_u64() == Some(0) {
        return Err(invalid("trading account was not found"));
    }
    if state["aid"].as_u64() != Some(account_id) {
        return Err(Error::new(
            ErrorKind::NetworkMismatch,
            "gateway returned a different trading account ID",
        ));
    }
    let Some(keystore) = keystore else {
        return Ok(
            json!({"account_id":account_id, "market":market, "account":"reachable", "signer":"not_configured"}),
        );
    };
    let signer = wallet::load(&keystore)?.address();
    if let Some(name) = api_key_name {
        let keys = client
            .api_keys_json(market, owner, Some(account_id), None)
            .await?;
        let matches = keys.as_array().is_some_and(|keys| {
            keys.iter().any(|key| {
                key["name"].as_str() == Some(&name)
                    && key["publicKey"]
                        .as_str()
                        .and_then(|key| key.parse::<Address>().ok())
                        == Some(signer)
            })
        });
        if !matches {
            return Err(Error::new(
                ErrorKind::MissingConfiguration,
                "the named API key does not match the local signing address",
            ));
        }
    } else if signer != owner {
        return Err(Error::new(
            ErrorKind::MissingConfiguration,
            "master signing address does not match the account owner",
        ));
    }
    Ok(
        json!({"account_id":account_id, "market":market, "account":"reachable", "signer":"matched", "signing_address":signer}),
    )
}

pub(crate) async fn submit_or_preview(
    client: &TradingClient,
    action: &PreparedAction,
    auth: Write,
) -> Result<Value> {
    if auth.dry_run {
        return Ok(action.preview().clone());
    }
    let keystore = auth
        .keystore
        .as_deref()
        .ok_or_else(|| invalid("a keystore is required to submit"))?;
    let signer = wallet::load(keystore)?;
    Ok(json!(
        client
            .submit(action, &signer, auth.api_key_name.as_deref())
            .await?
    ))
}

async fn authorize(
    client: &TradingClient,
    owner: Address,
    action: sodex_sdk::trading::authorization::Authorization,
    market: Option<MarketArg>,
    auth: Write,
) -> Result<Value> {
    use sodex_sdk::trading::authorization::Authorization;
    if auth.api_key_name.is_some() {
        return Err(invalid(
            "authorization requires the master wallet; omit the API key name",
        ));
    }
    let market = market.map(Market::from);
    let mut preview = action.preview(client.config().network(), owner)?;
    if auth.dry_run {
        if let Some(market) = market {
            preview["market"] = json!(market);
        }
        return Ok(preview);
    }
    let path = auth
        .keystore
        .as_deref()
        .ok_or_else(|| invalid("a master keystore is required"))?;
    let signer = wallet::load(path)?;
    match (action, market) {
        (action, None) => Ok(json!(client.authorize(owner, &action, &signer).await?)),
        (Authorization::Register(key), Some(market)) => Ok(json!(
            client
                .register_api_key(owner, market, &key, &signer)
                .await?
        )),
        (Authorization::Builder { .. }, Some(_)) => {
            Err(invalid("builder approval applies to both markets"))
        }
    }
}

#[cfg(test)]
#[test]
fn dual_revocation_status_preserves_unknown_outcomes() {
    use sodex_sdk::trading::trader::DualRevocation;

    let ok = || {
        Ok(Submission {
            status: "submitted",
            reference: "revoke".into(),
            data: Value::Null,
            items: Vec::new(),
        })
    };
    let rejected = || Err(Error::new(ErrorKind::BusinessRejected, "rejected"));
    let unknown = || Err(Error::new(ErrorKind::SubmissionUnknown, "unknown"));

    for (spot, perps, expected) in [
        (ok(), ok(), "submitted"),
        (ok(), rejected(), "partial"),
        (rejected(), rejected(), "rejected"),
        (unknown(), unknown(), "unknown"),
        (unknown(), rejected(), "unknown"),
    ] {
        let json = dual_revocation_json(DualRevocation { spot, perps });
        assert_eq!(json["status"], expected);
    }
}
