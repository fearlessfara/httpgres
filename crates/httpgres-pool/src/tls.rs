//! Upstream PostgreSQL TLS configuration (`sslmode` + custom CAs).

use std::path::Path;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as TlsError, RootCertStore, SignatureScheme,
};
use thiserror::Error;
use tokio_postgres::config::SslMode;
use tokio_postgres::NoTls;
use tokio_postgres_rustls::MakeRustlsConnect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamSslMode {
    Disable,
    /// Encrypt; do not verify certificates (libpq `require`).
    Require,
    /// Encrypt; verify certificate against CA; no hostname check (`verify-ca`).
    VerifyCa,
    /// Encrypt; verify certificate and hostname (`verify-full`).
    VerifyFull,
}

impl UpstreamSslMode {
    pub fn parse(s: &str) -> Result<Self, TlsConfigError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "disable" | "false" | "off" => Ok(Self::Disable),
            "require" => Ok(Self::Require),
            "verify-ca" | "verify_ca" => Ok(Self::VerifyCa),
            "verify-full" | "verify_full" => Ok(Self::VerifyFull),
            other => Err(TlsConfigError::InvalidSslMode(other.to_string())),
        }
    }

    pub fn tokio_ssl_mode(self) -> SslMode {
        match self {
            Self::Disable => SslMode::Disable,
            Self::Require | Self::VerifyCa | Self::VerifyFull => SslMode::Require,
        }
    }
}

#[derive(Debug, Error)]
pub enum TlsConfigError {
    #[error("invalid upstream sslmode `{0}` (expected disable|require|verify-ca|verify-full)")]
    InvalidSslMode(String),
    #[error("upstream TLS root cert error: {0}")]
    RootCert(String),
    #[error("verify-ca/verify-full require HTTPGRES_UPSTREAM_SSLROOTCERT or system/native roots")]
    MissingRoots,
}

#[derive(Clone)]
pub enum UpstreamTls {
    Disable,
    Rustls(MakeRustlsConnect),
}

impl std::fmt::Debug for UpstreamTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disable => f.write_str("UpstreamTls::Disable"),
            Self::Rustls(_) => f.write_str("UpstreamTls::Rustls(..)"),
        }
    }
}

impl UpstreamTls {
    pub fn from_mode(
        mode: UpstreamSslMode,
        rootcert: Option<&Path>,
    ) -> Result<Self, TlsConfigError> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        match mode {
            UpstreamSslMode::Disable => Ok(Self::Disable),
            UpstreamSslMode::Require => {
                let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
                    .with_safe_default_protocol_versions()
                    .map_err(|e| TlsConfigError::RootCert(e.to_string()))?
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(NoVerifier))
                    .with_no_client_auth();
                Ok(Self::Rustls(MakeRustlsConnect::new(config)))
            }
            UpstreamSslMode::VerifyCa => {
                let roots = load_roots(rootcert)?;
                let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
                    .with_safe_default_protocol_versions()
                    .map_err(|e| TlsConfigError::RootCert(e.to_string()))?
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(CaOnlyVerifier {
                        roots,
                        provider: Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
                    }))
                    .with_no_client_auth();
                Ok(Self::Rustls(MakeRustlsConnect::new(config)))
            }
            UpstreamSslMode::VerifyFull => {
                let roots = load_roots(rootcert)?;
                let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
                    .with_safe_default_protocol_versions()
                    .map_err(|e| TlsConfigError::RootCert(e.to_string()))?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                Ok(Self::Rustls(MakeRustlsConnect::new(config)))
            }
        }
    }

    pub fn is_disabled(&self) -> bool {
        matches!(self, Self::Disable)
    }
}

fn load_roots(rootcert: Option<&Path>) -> Result<RootCertStore, TlsConfigError> {
    let mut roots = RootCertStore::empty();
    if let Some(path) = rootcert {
        let pem = std::fs::read(path).map_err(|e| TlsConfigError::RootCert(e.to_string()))?;
        let mut cursor = std::io::Cursor::new(pem);
        let certs: Vec<_> = rustls_pemfile::certs(&mut cursor)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| TlsConfigError::RootCert(e.to_string()))?;
        for cert in certs {
            roots
                .add(cert)
                .map_err(|e| TlsConfigError::RootCert(e.to_string()))?;
        }
    } else {
        // Prefer native roots; fall back to webpki Mozilla roots.
        let native = rustls_native_certs::load_native_certs();
        for cert in native.certs {
            let _ = roots.add(cert);
        }
        if roots.is_empty() {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
    }
    if roots.is_empty() {
        return Err(TlsConfigError::MissingRoots);
    }
    Ok(roots)
}

#[derive(Debug)]
struct NoVerifier;

impl ServerCertVerifier for NoVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Verify chain against configured CAs but skip hostname matching (libpq verify-ca).
#[derive(Debug)]
struct CaOnlyVerifier {
    roots: RootCertStore,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for CaOnlyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
            Arc::new(self.roots.clone()),
            Arc::clone(&self.provider),
        )
        .build()
        .map_err(|e| TlsError::General(e.to_string()))?;
        // Dummy name: hostname mismatch is acceptable for verify-ca.
        let dummy = ServerName::try_from("postgres.invalid")
            .map_err(|_| TlsError::General("invalid dummy server name".into()))?;
        match verifier.verify_server_cert(end_entity, intermediates, &dummy, &[], now) {
            Ok(v) => Ok(v),
            Err(TlsError::InvalidCertificate(rustls::CertificateError::NotValidForName))
            | Err(TlsError::InvalidCertificate(
                rustls::CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            Err(e) => Err(e),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Helper so call sites can cancel with the right TLS connector.
pub async fn cancel_with_tls(
    token: &tokio_postgres::CancelToken,
    tls: &UpstreamTls,
) -> Result<(), tokio_postgres::Error> {
    match tls {
        UpstreamTls::Disable => token.cancel_query(NoTls).await,
        UpstreamTls::Rustls(c) => token.cancel_query(c.clone()).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modes() {
        assert_eq!(
            UpstreamSslMode::parse("verify-full").unwrap(),
            UpstreamSslMode::VerifyFull
        );
        assert!(UpstreamSslMode::parse("nope").is_err());
    }
}
