//! Lightweight OpenTelemetry tracing hooks.
//!
//! Prometheus `/metrics` remains the primary operational signal. When
//! `HTTPGRES_OTEL_ENDPOINT` (or `OTEL_EXPORTER_OTLP_ENDPOINT`) is set and the
//! `otel` feature is enabled, spans are exported via OTLP/HTTP. Otherwise
//! handlers still emit structured `tracing` spans suitable for later wiring.

use tracing::info;

#[cfg(feature = "otel")]
mod export {
    use anyhow::Context;
    use opentelemetry::trace::TracerProvider as _;
    use opentelemetry_otlp::WithExportConfig;
    use opentelemetry_sdk::trace::SdkTracerProvider;
    use tracing::info;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::EnvFilter;

    pub struct OtelGuard {
        provider: SdkTracerProvider,
    }

    impl Drop for OtelGuard {
        fn drop(&mut self) {
            let _ = self.provider.shutdown();
        }
    }

    pub fn init(log_format: &str, endpoint: &str) -> anyhow::Result<Option<OtelGuard>> {
        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_http()
            .with_endpoint(endpoint.trim_end_matches('/').to_string())
            .build()
            .context("build OTLP span exporter")?;

        let provider = SdkTracerProvider::builder()
            .with_resource(
                opentelemetry_sdk::Resource::builder()
                    .with_service_name("httpgres")
                    .build(),
            )
            .with_batch_exporter(exporter)
            .build();

        let tracer = provider.tracer("httpgres");
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

        // Attach OTEL before the fmt layer so the Layer<S> type is independent of json vs text.
        let registry = tracing_subscriber::registry()
            .with(filter)
            .with(tracing_opentelemetry::layer().with_tracer(tracer));

        match log_format {
            "json" => {
                registry
                    .with(tracing_subscriber::fmt::layer().json().flatten_event(true))
                    .try_init()
                    .ok();
            }
            _ => {
                registry
                    .with(tracing_subscriber::fmt::layer())
                    .try_init()
                    .ok();
            }
        }

        info!(%endpoint, "OpenTelemetry OTLP export enabled");
        Ok(Some(OtelGuard { provider }))
    }
}

/// Guard that flushes OTEL on drop when export is active.
pub struct TracingGuard {
    #[cfg(feature = "otel")]
    _inner: Option<export::OtelGuard>,
}

/// Initialise logging + optional OpenTelemetry.
///
/// Returns a guard that must be held for the process lifetime so pending spans
/// flush on shutdown.
pub fn init(log_format: &str, otel_endpoint: Option<&str>) -> anyhow::Result<TracingGuard> {
    let endpoint = otel_endpoint
        .map(str::to_string)
        .or_else(|| std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").ok())
        .filter(|s| !s.is_empty());

    #[cfg(feature = "otel")]
    {
        if let Some(ref ep) = endpoint {
            let guard = export::init(log_format, ep)?;
            return Ok(TracingGuard { _inner: guard });
        }
    }

    #[cfg(not(feature = "otel"))]
    if endpoint.is_some() {
        eprintln!(
            "warning: HTTPGRES_OTEL_ENDPOINT set but binary built without `otel` feature; \
             Prometheus /metrics and structured tracing remain available"
        );
    }

    init_tracing_only(log_format)?;
    if endpoint.is_none() {
        info!("OpenTelemetry export disabled (set HTTPGRES_OTEL_ENDPOINT to enable)");
    }

    Ok(TracingGuard {
        #[cfg(feature = "otel")]
        _inner: None,
    })
}

fn init_tracing_only(format: &str) -> anyhow::Result<()> {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    match format {
        "json" => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .json()
                .flatten_event(true)
                .try_init()
                .ok();
        }
        _ => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .try_init()
                .ok();
        }
    }
    Ok(())
}
