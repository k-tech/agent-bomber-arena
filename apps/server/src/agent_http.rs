//! Remote HTTP agents: endpoint validation (SSRF guard), DNS pinning, request signing.

use agent_protocol::{DecideRequest, DecideResponse, PROTOCOL_VERSION};
use async_trait::async_trait;
use hmac::{Hmac, Mac};
use match_engine::{AdapterError, AgentAdapter};
use sha2::Sha256;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::time::Duration;

const MAX_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct EndpointPolicy {
    /// Allow loopback / private / CGNAT ranges (internal company agents, local development).
    pub allow_private: bool,
    /// Hosts allowed even when they resolve to private addresses.
    pub allowlist: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedEndpoint {
    pub url: url::Url,
    pub host: String,
    pub addr: SocketAddr,
}

fn is_always_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_link_local() // 169.254.0.0/16, cloud metadata
                || v4.is_documentation()
                || v4.octets()[0] == 0
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_always_blocked(IpAddr::V4(v4));
            }
            v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link-local
                || v6 == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254) // AWS metadata (IPv6)
        }
    }
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private(IpAddr::V4(v4));
            }
            v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

/// Validates an endpoint URL and resolves it once. The resolved address is pinned for the
/// whole match so DNS rebinding cannot redirect later requests.
pub async fn resolve_endpoint(raw: &str, policy: &EndpointPolicy) -> Result<ResolvedEndpoint, String> {
    let url = url::Url::parse(raw.trim()).map_err(|e| format!("invalid url: {e}"))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err("only http and https endpoints are allowed".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in the url are not allowed".into());
    }
    let host = url.host_str().ok_or("missing host")?.trim_matches(['[', ']']).to_string();
    let port = url.port_or_known_default().ok_or("missing port")?;
    let allowlisted = policy.allowlist.iter().any(|h| h.eq_ignore_ascii_case(&host));
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| "dns timeout".to_string())?
            .map_err(|e| format!("dns error: {e}"))?
            .collect(),
    };
    let addr = addrs.into_iter().next().ok_or("host did not resolve")?;
    let ip = addr.ip();
    if is_always_blocked(ip) {
        return Err(format!("address {ip} is not allowed"));
    }
    if is_private(ip) && !policy.allow_private && !allowlisted {
        return Err(format!(
            "address {ip} is private; set ARENA_ALLOW_PRIVATE_ENDPOINTS=true or add the host to ARENA_ENDPOINT_ALLOWLIST"
        ));
    }
    Ok(ResolvedEndpoint { url, host, addr })
}

pub fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

pub struct HttpAdapter {
    client: reqwest::Client,
    url: url::Url,
    secret: String,
}

impl HttpAdapter {
    pub fn new(ep: &ResolvedEndpoint, secret: &str, timeout_ms: u64) -> Result<Self, String> {
        let mut b = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(timeout_ms + 500))
            .connect_timeout(Duration::from_millis(timeout_ms.min(3000)))
            .user_agent(concat!("agent-bomber-arena/", env!("CARGO_PKG_VERSION")))
            .pool_max_idle_per_host(2);
        if ep.host.parse::<IpAddr>().is_err() {
            b = b.resolve(&ep.host, ep.addr);
        }
        Ok(Self { client: b.build().map_err(|e| e.to_string())?, url: ep.url.clone(), secret: secret.to_string() })
    }
}

#[async_trait]
impl AgentAdapter for HttpAdapter {
    async fn decide(&self, req: DecideRequest) -> Result<DecideResponse, AdapterError> {
        let body = serde_json::to_vec(&req).map_err(|e| AdapterError::Transport(e.to_string()))?;
        let ts = crate::db::now_ms();
        let sig = sign(&self.secret, ts, &body);
        let resp = self
            .client
            .post(self.url.clone())
            .header("content-type", "application/json")
            .header("x-arena-protocol", PROTOCOL_VERSION)
            .header("x-arena-match", &req.match_id)
            .header("x-arena-player", &req.player_id)
            .header("x-arena-request-id", &req.request_id)
            .header("x-arena-timestamp", ts.to_string())
            .header("x-arena-signature", sig)
            .body(body)
            .send()
            .await
            .map_err(|e| if e.is_timeout() { AdapterError::Timeout } else { AdapterError::Transport(short(&e)) })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(AdapterError::Http(status.as_u16()));
        }
        let mut bytes = Vec::new();
        let mut stream = resp;
        while let Some(chunk) = stream.chunk().await.map_err(|e| {
            if e.is_timeout() { AdapterError::Timeout } else { AdapterError::Transport(short(&e)) }
        })? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_RESPONSE_BYTES {
                return Err(AdapterError::InvalidJson("response larger than 64 KiB".into()));
            }
        }
        serde_json::from_slice::<DecideResponse>(&bytes).map_err(|e| AdapterError::InvalidJson(e.to_string()))
    }
}

fn short(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    if let Some(src) = std::error::Error::source(e) {
        s = format!("{s}: {src}");
    }
    s.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(private: bool) -> EndpointPolicy {
        EndpointPolicy { allow_private: private, allowlist: vec!["agent.internal".into()] }
    }

    #[tokio::test]
    async fn blocks_metadata_and_private() {
        assert!(resolve_endpoint("http://169.254.169.254/latest", &policy(true)).await.is_err());
        assert!(resolve_endpoint("http://[fe80::1]/x", &policy(true)).await.is_err());
        assert!(resolve_endpoint("http://0.0.0.0:80/", &policy(true)).await.is_err());
        assert!(resolve_endpoint("http://127.0.0.1:9000/agent/decide", &policy(false)).await.is_err());
        assert!(resolve_endpoint("http://10.1.2.3/agent", &policy(false)).await.is_err());
        assert!(resolve_endpoint("http://[::ffff:169.254.169.254]/", &policy(true)).await.is_err());
        assert!(resolve_endpoint("ftp://example.com/", &policy(true)).await.is_err());
        assert!(resolve_endpoint("http://user:pw@example.com/", &policy(true)).await.is_err());
        assert!(resolve_endpoint("http://127.0.0.1:9000/agent/decide", &policy(true)).await.is_ok());
        assert!(resolve_endpoint("http://8.8.8.8/agent", &policy(false)).await.is_ok());
    }

    #[test]
    fn signature_is_stable() {
        let a = sign("s3cret", 1700000000000, b"{}");
        assert_eq!(a, sign("s3cret", 1700000000000, b"{}"));
        assert!(a.starts_with("sha256="));
        assert_ne!(a, sign("other", 1700000000000, b"{}"));
    }
}
