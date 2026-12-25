#[cfg(feature = "http")]
use super::orders::cancel::OrderReference;
use super::{
    kind::ActionKind,
    orders::{batch::OrderBody, validation::invalid},
};

use crate::trading::signing::{self, Signer};
use crate::{B256, Market, Network, Result};

use alloy::primitives::keccak256;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct PreparedAction {
    network: Network,
    market: Market,
    kind: ActionKind,
    body: String,
    order_body: Option<Box<OrderBody>>,
    preview: Value,
    reference: String,
    batch: Option<Vec<String>>,
}

impl PreparedAction {
    pub(in crate::trading) fn new(
        network: Network,
        market: Market,
        kind: ActionKind,
        body: impl Serialize,
        mut preview: Value,
        reference: String,
    ) -> Result<Self> {
        let body = serde_json::to_string(&body).map_err(|error| invalid(error.to_string()))?;
        preview["status"] = json!("preview");
        preview["network"] = json!(network);
        preview["market"] = json!(market);
        preview["action"] = json!(kind.name());
        Ok(Self {
            network,
            market,
            kind,
            body,
            order_body: None,
            preview,
            reference,
            batch: None,
        })
    }

    pub fn preview(&self) -> &Value {
        &self.preview
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn market(&self) -> Market {
        self.market
    }

    pub fn action(&self) -> &'static str {
        self.kind.name()
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub(in crate::trading) fn with_batch(mut self, references: Vec<String>) -> Self {
        if matches!(self.kind, ActionKind::ReplaceOrder) {
            self.reference = references.join(",");
            self.preview["reference"] = json!(self.reference);
        }
        self.batch = Some(references);
        self
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn batch(&self) -> Option<&[String]> {
        self.batch.as_deref()
    }

    /// Use the direct Spot endpoint for a prepared single placement or cancellation.
    pub fn into_spot_single(mut self) -> Result<Self> {
        let (kind, body) = self.single_order_body()?.spot_single()?;
        self.preview["action"] = json!(kind.name());
        self.kind = kind;
        self.body = body;
        Ok(self)
    }

    pub fn payload_hash(&self) -> B256 {
        // Field order is part of the signed payload.
        keccak256(format!(
            r#"{{"type":"{}","params":{}}}"#,
            self.action(),
            self.body
        ))
    }

    pub fn digest(&self, nonce: u64) -> B256 {
        signing::digest(self.network, self.market, self.payload_hash(), nonce)
    }

    pub async fn sign(&self, signer: &impl Signer, nonce: u64) -> Result<String> {
        signing::sign(signer, self.digest(nonce)).await
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn kind(&self) -> &ActionKind {
        &self.kind
    }

    pub(super) fn with_order_body(mut self, body: OrderBody) -> Self {
        self.order_body = Some(Box::new(body));
        self
    }

    pub(super) fn single_order_body(&self) -> Result<&OrderBody> {
        if self.batch.is_some() {
            return Err(invalid("nested batches are not supported"));
        }
        self.order_body
            .as_deref()
            .ok_or_else(|| invalid("only trading placements or cancellations can be batched"))
    }

    #[cfg(test)]
    pub(in crate::trading) fn replace_test_preview(&mut self, preview: Value) {
        self.preview = preview;
    }

    pub(in crate::trading) fn spot_cancel_id(&self) -> Option<&str> {
        match self.order_body.as_deref()? {
            OrderBody::SpotCancel { cancels, .. } => Some(&cancels.first()?.cancel_id),
            _ => None,
        }
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn spot_cancel_target(
        &self,
        index: usize,
    ) -> Option<(Option<u64>, Option<&str>)> {
        let OrderBody::SpotCancel { cancels, .. } = self.order_body.as_deref()? else {
            return None;
        };
        let item = cancels.get(index)?;
        Some((item.order_id, item.original.as_deref()))
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn perps_cancel_target(&self, index: usize) -> Option<&OrderReference> {
        match self.order_body.as_deref()? {
            OrderBody::PerpsCancel { cancels, .. } => Some(&cancels.get(index)?.target),
            _ => None,
        }
    }
}
