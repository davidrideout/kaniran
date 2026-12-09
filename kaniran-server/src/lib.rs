//! `kaniran-server` — an [axum] HTTP service over the kaniran
//! segmentation/romanization pipeline.
//!
//! The dictionary backend is the memory-mapped rkyv snapshot, loaded once at
//! startup into a shared [`KaniranContext`] and held in [`AppState`]. Each
//! request clones the context's `Arc` (a refcount, not the caches) and runs
//! the pipeline on the blocking pool.
//!
//! # Configuration
//!
//! All via environment variables (see [`Config`]):
//! - `DATABASE_URL` — rkyv snapshot URL, e.g. `memory://…/snapshot.rkyv` (required)
//! - `KANIRAN_HTTP_HOST` — bind interface (default `0.0.0.0`)
//! - `KANIRAN_HTTP_PORT` — bind port (default `3000`)
//! - `KANIRAN_DEFAULT_LIMIT` — default beam width (default `5`)
//! - `KANIRAN_LOG` — `tracing` filter when `RUST_LOG` is unset (default `info`)
//! - `KANIRAN_MAX_TEXT_BYTES` — largest `text` accepted, in UTF-8 bytes
//!   (default `16384`); longer inputs get `413`
//! - `KANIRAN_MAX_BULK_TEXTS` — most texts in one `/segment/bulk` request
//!   (default `1000`); more get `413`
//! - `KANIRAN_MAX_BULK_BYTES` — most UTF-8 bytes summed over one
//!   `/segment/bulk` request's texts (default `32768`); more get `413`
//!
//! # Routes
//! - `GET /health` — liveness probe; JSON build timestamp, commit hash,
//!   kaniran-core version
//! - `GET /segment?text=…&format=…&limit=…`
//! - `POST /segment` — JSON body `{"text": …, "format": …, "limit": …}`
//! - `POST /segment/bulk` — JSON body `{"texts": […], "format": …, "limit": …}`;
//!   one result per text, in order
//! - `GET /docs` — Swagger UI, backed by the spec at
//!   `/api-docs/openapi.json`

pub mod build_info;
pub mod config;
mod error;
mod handlers;
mod openapi;
#[cfg(test)]
mod test_support;

use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use kaniran_core::conn::kani_context::KaniranContext;

use crate::openapi::ApiDoc;

pub use config::Config;
pub use error::ApiError;

/// Shared application state handed to every request.
#[derive(Clone)]
pub struct AppState {
    /// The process-wide dictionary context (rkyv snapshot + caches).
    pub ctx: Arc<KaniranContext>,
    /// Beam width used when a request omits `limit`.
    pub default_limit: usize,
    /// Largest `text` accepted, in UTF-8 bytes (see
    /// [`Config::max_text_bytes`]).
    pub max_text_bytes: usize,
    /// Most texts in one `/segment/bulk` request (see
    /// [`Config::max_bulk_texts`]).
    pub max_bulk_texts: usize,
    /// Most UTF-8 bytes summed over one `/segment/bulk` request's texts
    /// (see [`Config::max_bulk_bytes`]).
    pub max_bulk_bytes: usize,
}

/// Assemble the router: routes, Swagger UI, the `tower-http`
/// request-tracing layer, and the shared state.
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(handlers::health))
        .route(
            "/segment",
            get(handlers::segment_get).post(handlers::segment_post),
        )
        .route("/segment/bulk", post(handlers::segment_bulk))
        .merge(SwaggerUi::new("/docs").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
