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
}

impl ClientAddr {
    pub fn from_parts(
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
        trust_forwarded: bool,
    ) -> Self {
        let forwarded = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        let real_ip = headers.get("x-real-ip").and_then(|v| v.to_str().ok());
        Self {
            ip: client_ip_from_headers(peer.map(|a| a.ip()), trust_forwarded, forwarded, real_ip),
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
        Ok(Self::from_parts(
            peer,
            &parts.headers,
            state.trust_forwarded_headers,
        ))
    }
}
