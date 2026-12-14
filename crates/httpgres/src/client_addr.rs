//! Helpers to resolve client identity for abuse controls.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::HeaderMap;

use crate::auth_limit::client_ip_from_headers;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub struct ClientAddr {
    pub ip: String,
    /// Direct TCP peer address (before XFF), when known.
    pub peer: Option<SocketAddr>,
}

impl ClientAddr {
    pub fn from_parts(
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
        trust_forwarded: bool,
        peer_trusted_for_forwarding: bool,
    ) -> Self {
        let trust = trust_forwarded && peer_trusted_for_forwarding;
        let forwarded = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        let real_ip = headers.get("x-real-ip").and_then(|v| v.to_str().ok());
        Self {
            ip: client_ip_from_headers(peer.map(|a| a.ip()), trust, forwarded, real_ip),
            peer,
        }
    }
}

impl FromRequestParts<Arc<AppState>> for ClientAddr {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0);
        let peer_trusted = state.trusted_proxies.peer_is_trusted(peer.map(|p| p.ip()));
        Ok(Self::from_parts(
            peer,
            &parts.headers,
            state.trust_forwarded_headers,
            peer_trusted,
        ))
    }
}
