//! Optional gateway API keys with coarse scopes.
//!
//! When no keys are configured, Postgres role credentials remain the only
//! authentication (Neon connection string / Basic). When keys are configured,
//! SQL and metrics routes additionally require a matching bearer / `X-Api-Key`
//! with the appropriate scope. Postgres remains the authorization source of
//! truth for data access.

use std::collections::HashSet;

use axum::http::HeaderMap;
use blake3::Hasher;
use subtle::ConstantTimeEq;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiScope {
    Sql,
    Metrics,
    Ws,
}

impl ApiScope {
    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sql" => Some(Self::Sql),
            "metrics" => Some(Self::Metrics),
            "ws" | "websocket" => Some(Self::Ws),
            "admin" => None, // expanded below
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct KeyEntry {
    /// blake3 hash of the raw key material (hex). Compared in constant time.
    hash_hex: String,
    scopes: HashSet<ApiScope>,
}

#[derive(Debug, Clone, Default)]
pub struct ApiKeyStore {
    entries: Vec<KeyEntry>,
}

impl ApiKeyStore {
    /// Parse `key:scope,scope;key2:scope` (scopes: sql, metrics, ws, admin).
    /// `admin` expands to all scopes. Empty / whitespace → disabled store.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Ok(Self::default());
        }
        let mut entries = Vec::new();
        for part in spec.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let (key, scopes_str) = part
                .split_once(':')
                .ok_or_else(|| format!("api key entry missing scopes: {part}"))?;
            let key = key.trim();
            if key.is_empty() {
                return Err("empty api key material".into());
            }
            let mut scopes = HashSet::new();
            for s in scopes_str.split(',') {
                let s = s.trim();
                if s.is_empty() {
                    continue;
                }
                if s.eq_ignore_ascii_case("admin") {
                    scopes.insert(ApiScope::Sql);
                    scopes.insert(ApiScope::Metrics);
                    scopes.insert(ApiScope::Ws);
                    continue;
                }
                let scope =
                    ApiScope::parse(s).ok_or_else(|| format!("unknown api key scope '{s}'"))?;
                scopes.insert(scope);
            }
            if scopes.is_empty() {
                return Err(format!("api key has no scopes: {key}"));
            }
            entries.push(KeyEntry {
                hash_hex: hash_key(key),
                scopes,
            });
        }
        Ok(Self { entries })
    }

    pub fn enabled(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn authorize(&self, headers: &HeaderMap, need: ApiScope) -> Result<(), ApiKeyError> {
        if !self.enabled() {
            return Ok(());
        }
        let presented = extract_api_key(headers).ok_or(ApiKeyError::Missing)?;
        let presented_hash = hash_key(&presented);
        for entry in &self.entries {
            let ok = entry
                .hash_hex
                .as_bytes()
                .ct_eq(presented_hash.as_bytes())
                .into();
            if ok {
                if entry.scopes.contains(&need) {
                    return Ok(());
                }
                return Err(ApiKeyError::Forbidden);
            }
        }
        Err(ApiKeyError::Invalid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeyError {
    Missing,
    Invalid,
    Forbidden,
}

fn hash_key(key: &str) -> String {
    let mut hasher = Hasher::new();
    hasher.update(b"httpgres-api-key-v1:");
    hasher.update(key.as_bytes());
    hex_encode(hasher.finalize().as_bytes())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

fn extract_api_key(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let v = v.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    if let Some(v) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(rest) = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
        {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn disabled_allows() {
        let store = ApiKeyStore::default();
        let headers = HeaderMap::new();
        assert!(store.authorize(&headers, ApiScope::Sql).is_ok());
    }

    #[test]
    fn bearer_grants_scope() {
        let store = ApiKeyStore::parse("secret-key:sql,metrics").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer secret-key"),
        );
        assert!(store.authorize(&headers, ApiScope::Sql).is_ok());
        assert!(store.authorize(&headers, ApiScope::Metrics).is_ok());
        assert_eq!(
            store.authorize(&headers, ApiScope::Ws),
            Err(ApiKeyError::Forbidden)
        );
    }

    #[test]
    fn admin_expands() {
        let store = ApiKeyStore::parse("adm:admin").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("adm"));
        assert!(store.authorize(&headers, ApiScope::Ws).is_ok());
    }

    #[test]
    fn wrong_key_rejected() {
        let store = ApiKeyStore::parse("good:sql").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("bad"));
        assert_eq!(
            store.authorize(&headers, ApiScope::Sql),
            Err(ApiKeyError::Invalid)
        );
    }
}
