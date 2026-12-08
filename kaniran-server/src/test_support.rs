//! Shared fixtures for the unit tests.

use std::sync::{Arc, OnceLock};

use kaniran_core::conn::kani_context::KaniranContext;

use crate::AppState;

/// The dictionary context, built once per test binary from `DATABASE_URL`
/// / `kaniran.toml` (a `memory://<archive>.rkyv` URL); every test shares it.
pub(crate) fn shared_ctx() -> Arc<KaniranContext> {
    static CTX: OnceLock<Arc<KaniranContext>> = OnceLock::new();
    CTX.get_or_init(|| KaniranContext::from_env().expect("build the context from DATABASE_URL"))
        .clone()
}

/// Server state over [`shared_ctx`] with the `Config` defaults.
pub(crate) fn test_state() -> AppState {
    AppState {
        ctx: shared_ctx(),
        default_limit: 5,
        max_text_bytes: 16_384,
        max_bulk_texts: 1_000,
        max_bulk_bytes: 32_768,
    }
}
