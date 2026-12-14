use base64::Engine;
use blake3::Hasher;
use percent_encoding::percent_decode_str;
use thiserror::Error;
use url::Url;
use zeroize::Zeroize;

/// Opaque credential identity derived from a password without retaining plaintext.
///
/// Used as part of pool keys. Never log the digest as a "password fingerprint"
/// in user-facing telemetry with high cardinality; prefer opaque pool ids.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CredentialIdentity([u8; 32]);

impl CredentialIdentity {
    pub fn from_password(password: &str) -> Self {
        Self::from_password_with_pepper(password, None)
    }

    /// Derive identity with an optional deployment pepper (keyed blake3).
    /// When `pepper` is `None` or empty, falls back to the unkeyed v1 digest
    /// for back-compat with existing pool keys.
    pub fn from_password_with_pepper(password: &str, pepper: Option<&[u8]>) -> Self {
        if let Some(pepper) = pepper {
            if !pepper.is_empty() {
                let key = blake3::derive_key("httpgres-credential-pepper-v1", pepper);
                let mut hasher = Hasher::new_keyed(&key);
                hasher.update(b"httpgres-credential-v1:");
                hasher.update(password.as_bytes());
                return Self(*hasher.finalize().as_bytes());
            }
        }
        let mut hasher = Hasher::new();
        hasher.update(b"httpgres-credential-v1:");
        hasher.update(password.as_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    /// Short hex for internal diagnostics only (never metrics labels).
    pub fn debug_hex(&self) -> String {
        hex_encode(&self.0[..8])
    }
}

impl std::fmt::Debug for CredentialIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CredentialIdentity(***)")
    }
}

#[derive(Clone)]
pub struct ParsedCredentials {
    pub username: String,
    pub password: String,
    pub database: String,
    pub identity: CredentialIdentity,
}

impl ParsedCredentials {
    /// Recompute [`CredentialIdentity`] with a deployment pepper.
    pub fn rekey_identity(&mut self, pepper: Option<&[u8]>) {
        self.identity = CredentialIdentity::from_password_with_pepper(&self.password, pepper);
    }
}

impl Drop for ParsedCredentials {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

impl std::fmt::Debug for ParsedCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParsedCredentials")
            .field("username", &self.username)
            .field("password", &"***")
            .field("database", &self.database)
            .field("identity", &self.identity)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum AuthParseError {
    #[error("missing credentials")]
    Missing,
    #[error("invalid authorization header")]
    InvalidHeader,
    #[error("invalid connection string: {0}")]
    InvalidConnectionString(String),
    #[error("connection string missing username")]
    MissingUsername,
    #[error("connection string missing password")]
    MissingPassword,
    #[error("connection string missing database")]
    MissingDatabase,
}

pub fn parse_connection_string(conn: &str) -> Result<ParsedCredentials, AuthParseError> {
    let normalized = if conn.starts_with("postgres://") || conn.starts_with("postgresql://") {
        conn.to_string()
    } else {
        format!("postgresql://{conn}")
    };

    let url = Url::parse(&normalized)
        .map_err(|e| AuthParseError::InvalidConnectionString(e.to_string()))?;

    // `url` returns percent-encoded userinfo/path; Postgres credentials must be decoded.
    let username = percent_decode_component(url.username());
    if username.is_empty() {
        return Err(AuthParseError::MissingUsername);
    }

    let password = percent_decode_component(url.password().ok_or(AuthParseError::MissingPassword)?);

    let database = url
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("");
    let database = percent_decode_component(database);
    if database.is_empty() {
        return Err(AuthParseError::MissingDatabase);
    }

    let identity = CredentialIdentity::from_password(&password);
    Ok(ParsedCredentials {
        username,
        password,
        database,
        identity,
    })
}

fn percent_decode_component(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

pub fn parse_basic_auth(header: &str) -> Result<(String, String), AuthParseError> {
    let rest = header
        .strip_prefix("Basic ")
        .or_else(|| header.strip_prefix("basic "))
        .ok_or(AuthParseError::InvalidHeader)?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(rest.trim())
        .map_err(|_| AuthParseError::InvalidHeader)?;
    let decoded = String::from_utf8(decoded).map_err(|_| AuthParseError::InvalidHeader)?;
    let (user, pass) = decoded
        .split_once(':')
        .ok_or(AuthParseError::InvalidHeader)?;
    if user.is_empty() {
        return Err(AuthParseError::MissingUsername);
    }
    Ok((user.to_string(), pass.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_connection_string() {
        let c = parse_connection_string("postgresql://alice:s3cret@db.example/app").unwrap();
        assert_eq!(c.username, "alice");
        assert_eq!(c.password, "s3cret");
        assert_eq!(c.database, "app");
        assert_eq!(c.identity, CredentialIdentity::from_password("s3cret"));
    }

    #[test]
    fn percent_decodes_userinfo_and_database() {
        let c = parse_connection_string("postgresql://user%40x:p%40ss%2Fword@db.example/my%2Fdb")
            .unwrap();
        assert_eq!(c.username, "user@x");
        assert_eq!(c.password, "p@ss/word");
        assert_eq!(c.database, "my/db");
        assert_eq!(c.identity, CredentialIdentity::from_password("p@ss/word"));
    }

    #[test]
    fn different_passwords_different_identity() {
        assert_ne!(
            CredentialIdentity::from_password("a"),
            CredentialIdentity::from_password("b")
        );
    }

    #[test]
    fn basic_auth() {
        let (u, p) = parse_basic_auth("Basic YWxpY2U6c2VjcmV0").unwrap();
        assert_eq!(u, "alice");
        assert_eq!(p, "secret");
    }

    #[test]
    fn credentials_debug_redacts_password() {
        let c = parse_connection_string("postgresql://alice:s3cret@db.example/app").unwrap();
        let dbg = format!("{c:?}");
        assert!(dbg.contains("alice"));
        assert!(dbg.contains("***"));
        assert!(!dbg.contains("s3cret"));
    }

    #[test]
    fn pepper_changes_identity() {
        let a = CredentialIdentity::from_password("s3cret");
        let b = CredentialIdentity::from_password_with_pepper("s3cret", Some(b"pepper"));
        let c = CredentialIdentity::from_password_with_pepper("s3cret", Some(b"pepper"));
        assert_ne!(a, b);
        assert_eq!(b, c);
    }

    #[test]
    fn fuzzish_percent_encoded_roundtrip() {
        // Adversarial / fuzz-style inputs for connection-string parsing.
        let cases = [
            "postgresql://u%00:p@db.example/db",
            "postgresql://user:p%00ass@db.example/db",
            "postgresql://user:pass@db.example/%2e%2e",
            "postgresql://user:pass@db.example/db?sslmode=require",
            "postgresql://user:p%2Ass@db.example/my%20db",
            "postgres://a:b@h/d",
            "a:b@h/d",
        ];
        for c in cases {
            let _ = parse_connection_string(c);
        }
        // Valid with exotic percent encoding still yields consistent identity.
        let c = parse_connection_string("postgresql://u%73er:p%61ss@db.example/d%62").unwrap();
        assert_eq!(c.username, "user");
        assert_eq!(c.password, "pass");
        assert_eq!(c.database, "db");
        assert_eq!(c.identity, CredentialIdentity::from_password("pass"));
    }
}
