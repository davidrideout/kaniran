//! Lists every dictionary kanji form whose stored furigana differs between
//! two archives, for reviewing a change to the dump-time alignment
//! (`kaniran_core::kanji::kani_furigana`). Writes one tab-separated line per
//! changed form (id, seq, form, headword ruby before, after, full record
//! before, after) and prints the counts.
//!
//! Run with:
//!   cargo run --profile testing -p kaniran-audit --features rkyv --bin furigana_archive_diff -- \
//!     --old corpus/jmdict_2026_06_03/kaniran_ichiran_latest_fst.rkyv \
//!     --new corpus/jmdict_2026_06_03/kaniran_ichiran_latest_fst_2026_12_05.rkyv \
//!     --out furigana_diff.tsv

use std::io::Write;

use clap::Parser;
use kaniran_core::conn::kani_backend::KaniBackend;
use kaniran_core::conn::kani_context::KaniranContext;
use kaniran_core::kanji::kani_furigana::{kani_furigana_segments, KaniFuriganaSegment};

#[derive(Parser)]
struct Args {
    /// Archive before the change.
    #[arg(long)]
    old: String,
    /// Archive after the change.
    #[arg(long)]
    new: String,
    /// Where to write the changed forms.
    #[arg(long)]
    out: std::path::PathBuf,
}

/// `受(うけ)付(つけ)`.
fn ruby(segments: &[KaniFuriganaSegment]) -> String {
    segments
        .iter()
        .map(|segment| match &segment.reading {
            Some(reading) => format!("{}({reading})", segment.text),
            None => segment.text.clone(),
        })
        .collect()
}

fn open(path: &str) -> std::sync::Arc<KaniranContext> {
    let url = format!("memory://{}", std::fs::canonicalize(path).expect("archive path").display());
    KaniranContext::from_url(&url).expect("open archive")
}

fn main() {
    let args = Args::parse();
    let old = open(&args.old);
    let new = open(&args.new);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args.out).expect("create output"));

    // Base kanji forms carry ids below every generated conjugation's.
    let max_id = 5_600_000;
    let mut compared = 0usize;
    let mut changed = 0usize;
    let mut gained = 0usize;
    let mut lost = 0usize;
    for id in 1..=max_id {
        let before = old.store.kani_kanji_form_furigana(id).expect("old lookup");
        let after = new.store.kani_kanji_form_furigana(id).expect("new lookup");
        if before.is_none() && after.is_none() {
            continue;
        }
        compared += 1;
        if before == after {
            continue;
        }
        changed += 1;
        match (&before, &after) {
            (None, Some(_)) => gained += 1,
            (Some(_), None) => lost += 1,
            _ => {}
        }
        let form = new.store.kanji_text_by_id(id).expect("form row");
        let before = before.as_deref().unwrap_or_default();
        let after = after.as_deref().unwrap_or_default();
        writeln!(
            out,
            "{id}\t{}\t{}\t{}\t{}\t{before}\t{after}",
            form.seq,
            form.text,
            ruby(&kani_furigana_segments(&form.text, before)),
            ruby(&kani_furigana_segments(&form.text, after)),
        )
        .expect("write");
    }
    out.flush().expect("flush");
    println!(
        "{compared} forms with furigana in either archive; {changed} changed ({gained} gained one, {lost} lost one)"
    );
}
