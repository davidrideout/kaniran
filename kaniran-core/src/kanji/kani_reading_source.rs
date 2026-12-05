//! Where a kanji's readings come from, abstracted so the reading map and
//! alignment search in [`super::matching`] serve both the runtime context
//! and the dumper's in-memory rows. Rust-only; no upstream counterpart.

use super::readings::get_readings_cache;
use crate::conn::kani_backend::KaniBackend;
use crate::conn::kani_context::KaniranContext;
use crate::conn::KaniDbError;

/// Reading types the alignment never uses as candidates: nanori (name
/// readings). Upstream's `get-normal-readings` (`kanji.lisp:232`) passes
/// this as the `typeset` its cache query excludes.
pub const KANI_EXCLUDED_READING_TYPES: &[&str] = &["ja_na"];

/// Where the alignment reads one kanji's kanjidic data.
pub trait KaniReadingSource {
    /// The raw `(reading, type)` pairs of one kanji, in reading-id order,
    /// with [`KANI_EXCLUDED_READING_TYPES`] left out.
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError>;

    /// The okurigana kanjidic writes after each reading of one kanji, as
    /// `(reading, okurigana)` pairs, each pair once: 受 gives (う, かる),
    /// (う, け), (う, ける).
    fn reading_okurigana(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError>;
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

    fn reading_okurigana(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        for kanji_row in self.store.kanji_by_text(&kanji.to_string())? {
            for reading in self.store.readings_non_nanori_by_kanji_id(kanji_row.id)? {
                for okurigana in self.store.okurigana_texts_by_reading_id(reading.id)? {
                    let pair = (reading.text.clone(), okurigana.into_owned());
                    if !pairs.contains(&pair) {
                        pairs.push(pair);
                    }
                }
            }
        }
        Ok(pairs)
    }
}

/// Callers holding the context behind an `Arc` pass it as before.
impl<T: KaniReadingSource + ?Sized> KaniReadingSource for std::sync::Arc<T> {
    fn reading_pairs(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        (**self).reading_pairs(kanji)
    }

    fn reading_okurigana(&self, kanji: char) -> Result<Vec<(String, String)>, KaniDbError> {
        (**self).reading_okurigana(kanji)
    }
}
