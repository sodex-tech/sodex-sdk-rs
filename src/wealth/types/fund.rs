use super::subscription::FundSubscription;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundSummary {
    pub fund_id: String,
    pub name: String,
    pub fund_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trading_channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_recurring_buy: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tagline: Option<String>,
    pub fund_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nav: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aum: Option<String>,
    pub as_of: String,
    pub share: ShareToken,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<SpotMarket>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetail {
    #[serde(flatten)]
    pub fund_summary: FundSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inception_date: Option<String>,
    pub contracts: FundContracts,
    pub chain_config: Option<FundChainConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription: Option<FundSubscription>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundContracts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi_factory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi_issuer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi_rfq: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi_chain_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundChainConfig {
    pub asset_decimals: i64,
    pub min_deposit: String,
    pub min_redeem_shares: String,
    pub mgmt_fee_rate: String,
    pub perf_fee_rate: String,
    pub exchange_rate: String,
    pub paused: bool,
    pub as_of_block: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareToken {
    pub coin: String,
    pub address: String,
    pub decimals: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteToken {
    pub coin: String,
    pub decimals: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotMarket {
    pub symbol: String,
    pub symbol_id: i64,
    pub display_name: String,
    pub quote: QuoteToken,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Markets {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub quotes: Vec<MarketQuote>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketQuote {
    pub fund_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fund_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    pub price: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_close: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_pct: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi24h: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi1_m: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi1_y: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi3_y: Option<String>,
    #[serde(rename = "dcaReturnRate1Y", skip_serializing_if = "Option::is_none")]
    pub dca_return_rate_1y: Option<String>,
    #[serde(rename = "dcaReturnRate3Y", skip_serializing_if = "Option::is_none")]
    pub dca_return_rate_3y: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi_ytd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi_inception: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dividend_yield: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apy24h: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apy7d: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apy1_m: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apy1_y: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_high: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_low: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_volume: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_basis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_as_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceHistory {
    pub fund_id: String,
    pub symbol: String,
    pub interval: String,
    pub range: String,
    pub r#type: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub points: Vec<PricePoint>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub candles: Vec<PriceCandle>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PricePoint {
    pub ts: String,
    pub close: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCandle {
    pub ts: String,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingStatus {
    pub fund_id: String,
    pub vault: String,
    pub channel: String,
    pub closed_reason: Option<String>,
    pub next_channel: Option<String>,
    pub next_channel_at: Option<i64>,
    pub session_mode: String,
    pub rfq: Option<TradingStatusRfq>,
    pub batch: Option<TradingStatusBatch>,
    pub subscription: Option<TradingStatusSubscription>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingStatusRfq {
    pub address: String,
    pub quotable: bool,
    pub paused_by_maker: bool,
    pub min_buy_amount: String,
    pub min_sell_amount: String,
    pub expected_delivery_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingStatusBatch {
    pub opens_at: Option<i64>,
    pub cutoff_at: Option<i64>,
    pub expected_delivery_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingStatusSubscription {
    pub subscribe_deadline: i64,
    pub unsubscribe_deadline: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetInfo {
    #[serde(rename = "baseInfo")]
    pub base_info: WealthAssetBaseInfo,
    #[serde(rename = "marketInfo")]
    pub market_info: WealthAssetMarketInfo,
    #[serde(rename = "fundInfo")]
    pub fund_info: WealthAssetFundInfo,
    #[serde(rename = "contracts")]
    pub contracts: WealthAssetContracts,
    #[serde(rename = "chainConfig")]
    pub chain_config: WealthAssetChainConfig,
    #[serde(rename = "subscription")]
    pub subscription: WealthAssetSubscription,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetBaseInfo {
    #[serde(rename = "fullName")]
    pub full_name: String,
    #[serde(rename = "intro")]
    pub intro: String,
    #[serde(
        rename = "websiteInfoList",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub website_info_list: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetMarketInfo {
    #[serde(rename = "valueTradedUsd", skip_serializing_if = "Option::is_none")]
    pub value_traded_usd: Option<String>,
    #[serde(rename = "volume", skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(rename = "turnoverRate", skip_serializing_if = "Option::is_none")]
    pub turnover_rate: Option<String>,
    #[serde(rename = "highUsd", skip_serializing_if = "Option::is_none")]
    pub high_usd: Option<String>,
    #[serde(rename = "lowUsd", skip_serializing_if = "Option::is_none")]
    pub low_usd: Option<String>,
    #[serde(rename = "totalMarketCapUsd", skip_serializing_if = "Option::is_none")]
    pub total_market_cap_usd: Option<String>,
    #[serde(
        rename = "circulatingMarketCapUsd",
        skip_serializing_if = "Option::is_none"
    )]
    pub circulating_market_cap_usd: Option<String>,
    #[serde(rename = "totalShares", skip_serializing_if = "Option::is_none")]
    pub total_shares: Option<String>,
    #[serde(rename = "circulatingShares", skip_serializing_if = "Option::is_none")]
    pub circulating_shares: Option<String>,
    #[serde(rename = "peTtm", skip_serializing_if = "Option::is_none")]
    pub pettm: Option<String>,
    #[serde(rename = "pb", skip_serializing_if = "Option::is_none")]
    pub pb: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetFundInfo {
    #[serde(rename = "fundId")]
    pub fund_id: String,
    #[serde(rename = "symbol")]
    pub symbol: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "fundType")]
    pub fund_type: String,
    #[serde(rename = "fundStatus")]
    pub fund_status: String,
    #[serde(rename = "nav")]
    pub nav: String,
    #[serde(rename = "aum")]
    pub aum: String,
    #[serde(rename = "asOf")]
    pub as_of: String,
    #[serde(rename = "issuerName", skip_serializing_if = "Option::is_none")]
    pub issuer_name: Option<String>,
    #[serde(rename = "inceptionDate", skip_serializing_if = "Option::is_none")]
    pub inception_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetContracts {
    #[serde(rename = "vault")]
    pub vault: String,
    #[serde(rename = "market")]
    pub market: String,
    #[serde(rename = "asset")]
    pub asset: String,
    #[serde(rename = "subscription")]
    pub subscription: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetChainConfig {
    #[serde(rename = "assetDecimals")]
    pub asset_decimals: i64,
    #[serde(rename = "minDeposit")]
    pub min_deposit: String,
    #[serde(rename = "minRedeemShares")]
    pub min_redeem_shares: String,
    #[serde(rename = "mgmtFeeRate")]
    pub mgmt_fee_rate: String,
    #[serde(rename = "perfFeeRate")]
    pub perf_fee_rate: String,
    #[serde(rename = "exchangeRate")]
    pub exchange_rate: serde_json::Value,
    #[serde(rename = "paused")]
    pub paused: bool,
    #[serde(rename = "asOfBlock")]
    pub as_of_block: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetSubscription {
    #[serde(rename = "subscribeDeadline")]
    pub subscribe_deadline: i64,
    #[serde(rename = "unsubscribeDeadline")]
    pub unsubscribe_deadline: i64,
    #[serde(rename = "totalSubscribed")]
    pub total_subscribed: String,
    #[serde(rename = "minimumSubscribeAmount")]
    pub minimum_subscribe_amount: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WealthAssetListItem {
    #[serde(rename = "fundId")]
    pub fund_id: String,
    #[serde(rename = "symbol")]
    pub symbol: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "fundType")]
    pub fund_type: String,
    #[serde(rename = "fundStatus")]
    pub fund_status: String,
    #[serde(rename = "nav")]
    pub nav: String,
    #[serde(rename = "aum")]
    pub aum: String,
    #[serde(rename = "asOf")]
    pub as_of: String,
}
