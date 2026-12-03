use super::wallet;

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Address, Decimal, Error, ErrorKind, Market, Result,
    trading::{
        AccountQuery, HistoryQuery, TradingClient,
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
            auth,
        } => {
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
                _ => {
                    return Err(invalid(
                        "limit orders need price and quantity; IOC market orders need either quantity or funds",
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
            submit_or_preview(client, &request.prepare(network, market, &symbol)?, auth).await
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
            target,
            auth,
        } => {
            let symbol = client.resolve_symbol(market, &symbol).await?;
            let target = target.reference();
            let request = CancelRequest {
                account_id,
                cancel_id,
                target: target.clone(),
            };
            let action = request.prepare(network, market, &symbol)?;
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
    /// Register a public signing address in both markets.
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
    },
    /// Revoke a named key in a single market using its owner signer.
    Revoke {
        #[arg(value_enum)]
        market: MarketArg,
        name: String,
        #[arg(long)]
        account_id: u64,
        #[command(flatten)]
        auth: Write,
    },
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
            authorize(
                &client,
                owner,
                Authorization::Register(RegisterKey {
                    account_id,
                    name,
                    public_key,
                    expires_at,
                    policy,
                }),
                auth,
            )
            .await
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
                auth,
            )
            .await
        }
        ApiKey::List {
            market,
            owner,
            account_id,
        } => client.api_keys_json(market.into(), owner, account_id).await,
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
            let prepared =
                prepare_revoke_key(client.config().network(), market.into(), account_id, &name)?;
            submit_or_preview(&client, &prepared, auth).await
        }
    }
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
            .api_keys_json(market, owner, Some(account_id))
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

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, message)
}

async fn authorize(
    client: &TradingClient,
    owner: Address,
    action: sodex_sdk::trading::authorization::Authorization,
    auth: Write,
) -> Result<Value> {
    if auth.api_key_name.is_some() {
        return Err(invalid(
            "authorization requires the master wallet; omit the API key name",
        ));
    }
    let preview = action.preview(client.config().network(), owner)?;
    if auth.dry_run {
        return Ok(preview);
    }
    let path = auth
        .keystore
        .as_deref()
        .ok_or_else(|| invalid("a master keystore is required"))?;
    let signer = wallet::load(path)?;
    client.authorize(owner, &action, &signer).await
}
