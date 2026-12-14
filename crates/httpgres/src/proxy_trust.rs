//! Trusted reverse-proxy CIDR checks and WebSocket Origin allowlisting.

use std::net::IpAddr;

use ipnet::IpNet;

#[derive(Debug, Clone, Default)]
pub struct TrustedProxies {
    nets: Vec<IpNet>,
}

impl TrustedProxies {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Ok(Self::default());
        }
        let mut nets = Vec::new();
        for part in spec.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let net: IpNet = part
                .parse()
                .map_err(|e| format!("invalid trusted proxy CIDR '{part}': {e}"))?;
            nets.push(net);
        }
        Ok(Self { nets })
    }

    pub fn is_empty(&self) -> bool {
        self.nets.is_empty()
    }

    /// When CIDRs are configured, only peers inside them may supply forwarded IPs.
    pub fn peer_is_trusted(&self, peer: Option<IpAddr>) -> bool {
        if self.nets.is_empty() {
            return true;
        }
        let Some(ip) = peer else {
            return false;
        };
        self.nets.iter().any(|n| n.contains(&ip))
    }
}

#[derive(Debug, Clone, Default)]
pub struct OriginAllowlist {
    /// Exact origins (scheme://host[:port]) or `*` for any.
    origins: Vec<String>,
    allow_any: bool,
}

impl OriginAllowlist {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Ok(Self::default());
        }
        let mut origins = Vec::new();
        let mut allow_any = false;
        for part in spec.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if part == "*" {
                allow_any = true;
                continue;
            }
            // Basic sanity: require scheme.
            if !part.contains("://") {
                return Err(format!(
                    "WS allowed origin must include scheme (e.g. https://app.example): {part}"
                ));
            }
            origins.push(part.trim_end_matches('/').to_string());
        }
        Ok(Self { origins, allow_any })
    }

    pub fn enabled(&self) -> bool {
        self.allow_any || !self.origins.is_empty()
    }

    /// When allowlist is empty (disabled), all origins are accepted for back-compat.
    pub fn allows(&self, origin: Option<&str>) -> bool {
        if !self.enabled() {
            return true;
        }
        if self.allow_any {
            return true;
        }
        let Some(origin) = origin else {
            return false;
        };
        let normalized = origin.trim_end_matches('/');
        self.origins.iter().any(|o| o == normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn cidr_trust() {
        let t = TrustedProxies::parse("10.0.0.0/8,127.0.0.1/32").unwrap();
        assert!(t.peer_is_trusted(Some(IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3)))));
        assert!(t.peer_is_trusted(Some(IpAddr::V4(Ipv4Addr::LOCALHOST))));
        assert!(!t.peer_is_trusted(Some(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))));
        assert!(!t.peer_is_trusted(None));
    }

    #[test]
    fn empty_cidr_trusts_all_peers() {
        let t = TrustedProxies::default();
        assert!(t.peer_is_trusted(Some(IpAddr::V6(Ipv6Addr::LOCALHOST))));
    }

    #[test]
    fn origin_allowlist() {
        let a = OriginAllowlist::parse("https://app.example,https://admin.example:443").unwrap();
        assert!(a.allows(Some("https://app.example")));
        assert!(a.allows(Some("https://app.example/")));
        assert!(!a.allows(Some("https://evil.example")));
        assert!(!a.allows(None));
    }

    #[test]
    fn origin_disabled_allows() {
        let a = OriginAllowlist::default();
        assert!(a.allows(None));
        assert!(a.allows(Some("https://anything")));
    }
}
