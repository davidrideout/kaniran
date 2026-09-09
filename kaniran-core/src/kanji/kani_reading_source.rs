//! Where a kanji's readings come from, abstracted so the reading map and
//! alignment search in [`super::matching`] serve both the runtime context
//! and the dumper's in-memory rows. Rust-only; no upstream counterpart.

use super::readings::get_readings_cache;
use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;

/// Reading types the alignment never uses as candidates: nanori (name
/// readings). Upstream's `get-normal-readings` (`kanji.lisp:232`) passes
/// this as the `typeset` its cache query excludes.
pub const KANI_EXCLUDED_READING_TYPES: &[&str] = &["ja_na"];

/// The raw `(reading, type)` pairs of one kanji, in reading-id order,
/// with [`KANI_EXCLUDED_READING_TYPES`] left out.
pub trait KaniReadingSource {
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError>;
}

/// The runtime source: the kanji table through the process-wide reading
/// cache.
impl KaniReadingSource for KaniranContext {
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        let typeset: Vec<String> = KANI_EXCLUDED_READING_TYPES
            .iter()
            .map(|kind| kind.to_string())
            .collect();
        get_readings_cache(self, &kanji.to_string(), &typeset)
    }
}

/// Callers holding the context behind an `Arc` pass it as before.
impl<T: KaniReadingSource + ?Sized> KaniReadingSource for std::sync::Arc<T> {
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        (**self).reading_pairs(kanji)
    }
}
