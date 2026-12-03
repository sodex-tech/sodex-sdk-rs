use crate::{Error, ErrorKind, Result};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    #[default]
    Mainnet,
    Testnet,
}

impl Network {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
        }
    }

    pub const fn chain_id(self) -> u64 {
        match self {
            Self::Mainnet => 286623,
            Self::Testnet => 138565,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Market {
    Spot,
    Perps,
}

impl Market {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Spot => "spot",
            Self::Perps => "perps",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    network: Network,
    gateway: Url,
    websocket: Url,
    rpc: Url,
    max_response_bytes: usize,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self::new(Network::default())
    }
}

impl NetworkConfig {
    pub fn new(network: Network) -> Self {
        let name = network.name();
        Self {
            network,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            gateway: Url::parse(&format!("https://{name}-gw.sodex.dev/")).expect("static URL"),
            websocket: Url::parse(&format!("wss://{name}-gw.sodex.dev/")).expect("static URL"),
            rpc: Url::parse(&format!("https://{name}.valuechain.xyz/")).expect("static URL"),
        }
    }

    pub const fn network(&self) -> Network {
        self.network
    }

    pub fn with_gateway(mut self, url: &str) -> Result<Self> {
        self.gateway = directory_endpoint(url, &["http", "https"], false)?;
        Ok(self)
    }

    /// Explicitly allow a plaintext connection to a remote host.
    pub fn with_insecure_gateway(mut self, url: &str) -> Result<Self> {
        self.gateway = directory_endpoint(url, &["http", "https"], true)?;
        Ok(self)
    }

    pub fn with_websocket(mut self, url: &str) -> Result<Self> {
        self.websocket = directory_endpoint(url, &["ws", "wss"], false)?;
        Ok(self)
    }

    /// Explicitly allow a plaintext connection to a remote host.
    pub fn with_insecure_websocket(mut self, url: &str) -> Result<Self> {
        self.websocket = directory_endpoint(url, &["ws", "wss"], true)?;
        Ok(self)
    }

    pub fn with_rpc(mut self, url: &str) -> Result<Self> {
        self.rpc = endpoint(url, &["http", "https"], false)?;
        Ok(self)
    }

    /// Explicitly allow a plaintext connection to a remote host.
    pub fn with_insecure_rpc(mut self, url: &str) -> Result<Self> {
        self.rpc = endpoint(url, &["http", "https"], true)?;
        Ok(self)
    }

    /// Maximum size of a successful REST response body, in bytes.
    pub fn max_response_bytes(&self) -> usize {
        self.max_response_bytes
    }

    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Result<Self> {
        if max_bytes == 0 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "response byte limit must be positive",
            ));
        }
        self.max_response_bytes = max_bytes;
        Ok(self)
    }

    pub fn gateway(&self) -> &Url {
        &self.gateway
    }

    pub fn rpc(&self) -> &Url {
        &self.rpc
    }

    pub fn trading(&self, market: Market) -> Url {
        self.gateway
            .join(&format!("api/v1/{}/", market.name()))
            .expect("static path")
    }

    pub fn websocket(&self, market: Market) -> Url {
        self.websocket
            .join(&format!("ws/{}", market.name()))
            .expect("static path")
    }

    pub fn mainnet_only(&self, service: &str) -> Result<()> {
        if self.network == Network::Testnet {
            return Err(Error::new(
                ErrorKind::UnsupportedNetwork,
                format!("{service} requires mainnet"),
            ));
        }
        Ok(())
    }
}

fn endpoint(input: &str, schemes: &[&str], allow_plaintext: bool) -> Result<Url> {
    let url = Url::parse(input)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid endpoint URL"))?;
    if !schemes.contains(&url.scheme())
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "endpoint must use an allowed scheme and host without embedded credentials, query or fragment",
        ));
    }
    if !allow_plaintext && matches!(url.scheme(), "http" | "ws") {
        let loopback = match url.host() {
            Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        if !loopback {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "remote plaintext endpoints require explicit opt-in via with_insecure_gateway, with_insecure_websocket or with_insecure_rpc",
            ));
        }
    }
    Ok(url)
}

fn directory_endpoint(input: &str, schemes: &[&str], allow_plaintext: bool) -> Result<Url> {
    let mut url = endpoint(input, schemes, allow_plaintext)?;
    if !url.path().ends_with('/') {
        url.path_segments_mut()
            .expect("validated endpoint")
            .push("");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::{Market, Network, NetworkConfig};

    #[test]
    fn default_config_uses_mainnet_endpoints() {
        let config = NetworkConfig::default();
        assert_eq!(Network::default(), Network::Mainnet);
        assert_eq!(config.network(), Network::Mainnet);
        assert_eq!(config.gateway().host_str(), Some("mainnet-gw.sodex.dev"));
        assert_eq!(
            config.websocket(Market::Spot).host_str(),
            Some("mainnet-gw.sodex.dev")
        );
        assert_eq!(config.rpc().host_str(), Some("mainnet.valuechain.xyz"));
        let testnet = NetworkConfig::new(Network::Testnet);
        assert_eq!(testnet.network(), Network::Testnet);
        assert_eq!(testnet.rpc().host_str(), Some("testnet.valuechain.xyz"));
    }
    #[test]
    fn remote_plaintext_requires_opt_in() {
        let config = NetworkConfig::default();
        assert_eq!(
            config
                .clone()
                .with_gateway("http://example.com")
                .unwrap_err()
                .kind,
            crate::ErrorKind::InvalidInput
        );
        for host in ["localhost", "127.0.0.1:8080", "127.2.3.4", "[::1]"] {
            config
                .clone()
                .with_gateway(&format!("http://{host}"))
                .unwrap();
        }
        config
            .clone()
            .with_insecure_gateway("http://example.com")
            .unwrap();
        assert!(config.clone().with_websocket("ws://example.com").is_err());
        config
            .clone()
            .with_insecure_websocket("ws://example.com")
            .unwrap();
        assert!(
            config
                .clone()
                .with_rpc("http://localhost.example.com")
                .is_err()
        );
        config
            .clone()
            .with_insecure_rpc("http://example.com")
            .unwrap();
        assert!(config.with_max_response_bytes(0).is_err());
    }
}
