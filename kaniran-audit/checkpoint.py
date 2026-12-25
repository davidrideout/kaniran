"""Keep what a kaniran version gives, and compare two versions.

    python -I kaniran-audit/checkpoint.py make [--checkout DIR]
    python -I kaniran-audit/checkpoint.py make --match-ichiran
    python -I kaniran-audit/checkpoint.py compare OLD NEW

A version is named by the last commit that changed kaniran-core. OLD and NEW are git refs (0.5.0, HEAD,
4818bb3), or `ichiran`: kaniran's output under the match_ichiran setting.

`make` builds the checkout (default: this repository), checks it against both ledgers and keeps, in
`corpus/checkpoints/<commit>/`:

- `ledger_252k.tsv.gz`, `ledger_1_5m.tsv.gz`: the approved differences from ichiran;
- `words_252k.jsonl.gz`, `words_labelled.jsonl.gz`: the best path of every sentence, one
  {"text", "words": [[text, readings, entry ids, known], ...]} per line;
- `checkpoint.json`: {"commit", "made_on", "archive", "differ": {"252k": 80000, "1_5m": 400000}}.

It then rewrites `kaniran-audit/checkpoints.tsv`, one row per version. Every version is scored again with
the labels of today, on the labelled sentences all versions have, so the rows can be compared.

`compare` counts the labelled words fixed (wrong in OLD, nothing wrong there in NEW) and broken (the other
way round), and the sentences of the 252k whose best path changed. A word wrong in both, in the same or
another way, is neither. It writes, in NEW's folder:

- `labelled_changes_from_<OLD>.jsonl`: every such word;
- `252k_changes_from_<OLD>.jsonl`: the changed sentences in random order, so the first 200 are a sample.

Sentences of the labelled test set are counted and never written.

Needs pyarrow and the files under `corpus/`.
"""
import argparse
import collections
import datetime
import gzip
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
CORPUS = REPO / "corpus"
CHECKPOINTS = CORPUS / "checkpoints"
TABLE = REPO / "kaniran-audit" / "checkpoints.tsv"
JMDICT = CORPUS / "jmdict_2026_06_03"
ARCHIVE = JMDICT / "kaniran_ichiran_latest_fst.rkyv"
FIXTURES = {
    "252k": JMDICT / "cli_full_ichiran_latest_2026_06_09.parquet",
    "1_5m": JMDICT / "cli_full_1_5m_ichiran_latest_2026_06_10.parquet",
}
BENCH = CORPUS / "segmentation_benchmark_2026_12_10"
sys.path[:0] = [str(BENCH / "work"), str(CORPUS / "labelled-data")]
import labelled_data  # noqa: E402
import render  # noqa: E402
import score  # noqa: E402
import score_gold  # noqa: E402

ICHIRAN = "ichiran"
# labelled set -> its columns of checkpoints.tsv; a divided set has a dev and a test column
JUDGED_SETS = {
    "gold_1_5m": "mixed_1000",
    "gold_tatoeba": "tatoeba",
    "gold_games": "games_anime",
    "gold_anime": "games_anime",
    "gold_games_narration": "games_anime",
    "gold_dq3_kana": "games_anime",
}
GROUPS = ("mixed_1000", "tatoeba_dev", "tatoeba_test", "games_anime_dev", "games_anime_test", "hand_annotated")
COLUMNS = ("version", "commit", "made_on", "differ_252k", "differ_1_5m", "labelled_sentences") + GROUPS


# --- versions ---------------------------------------------------------------

def git(*arguments, checkout=REPO):
    return subprocess.run(["git", "-C", str(checkout), *arguments], check=True, capture_output=True, text=True).stdout.strip()


def commit_of(ref, checkout=REPO):
    """The last commit up to `ref` that changed kaniran-core, 8 characters; `ichiran` stays."""
    return ref if ref == ICHIRAN else git("log", "-1", "--format=%H", ref, "--", "kaniran-core", checkout=checkout)[:8]


def tags_by_commit():
    """{commit of a tag: the tag}, the first tag of each commit."""
    found = {}
    for tag in git("tag", "--sort=creatordate").splitlines():
        found.setdefault(commit_of(tag), tag)
    return found


# --- kaniran's output -------------------------------------------------------

def build(checkout):
    """(cli_full_test, kaniran-server) of `checkout`."""
    for arguments in (["-p", "kaniran-audit", "--bin", "cli_full_test", "--features", "rkyv"], ["-p", "kaniran-server"]):
        subprocess.run(["cargo", "build", "--profile", "testing", *arguments], cwd=checkout, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", checkout / "target")) / "testing"
    return target / "cli_full_test", target / "kaniran-server"


def settings(match_ichiran=False, **more):
    return {**os.environ, "DATABASE_URL": f"memory://{ARCHIVE}", "MATCH_ICHIRAN": str(match_ichiran).lower(), **more}


def check_ledger(gate, corpus, folder):
    """Check every sentence of `corpus`, keep the ledger in `folder`; the number of approved differences."""
    ledger = FIXTURES[corpus].with_suffix(".ledger.tsv")
    log_path = folder / f"gate_{corpus}.log"
    print(f"{corpus}: checking against {ledger.name}, log {log_path}", flush=True)
    with open(log_path, "w", encoding="utf-8") as log:
        status = subprocess.run([gate, "--path", FIXTURES[corpus]], env=settings(), stdout=log, stderr=log).returncode
    if status:
        raise SystemExit(f"{corpus}: some sentences do not have their approved output, see {log_path}.\n"
                         f"Once the changes are approved: {gate} --path {FIXTURES[corpus]} --write-ledger <commit>")
    log_path.unlink()
    with open(ledger, "rb") as source, gzip.open(folder / f"ledger_{corpus}.tsv.gz", "wb") as kept:
        shutil.copyfileobj(source, kept)
    with open(ledger, encoding="utf-8") as rows:
        return sum(1 for _row in rows) - 1


def fixture_sentences(corpus):
    import pyarrow.parquet

    sentences = []
    for batch in pyarrow.parquet.ParquetFile(FIXTURES[corpus]).iter_batches(columns=["args"]):
        sentences += [json.loads(arguments)[0] for arguments in batch.column(0).to_pylist()]
    return sentences


def best_path(url, text):
    """[[text, readings, entry ids, known], ...] of the best path the server at `url` gives."""
    return [[word["text"], word["kana"], word["seq"], word["known"]] for word in render.best_path(render.fetch(url, text))]


def write_words(server, texts, path, match_ichiran):
    """The best path of every text, from a kaniran-server of its own, to `path`."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    url = f"http://127.0.0.1:{port}/segment"
    environment = settings(match_ichiran, KANIRAN_HTTP_HOST="127.0.0.1", KANIRAN_HTTP_PORT=str(port), KANIRAN_LOG="warn")
    process = subprocess.Popen([server], env=environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _attempt in range(120):
            try:
                best_path(url, "テスト")
                break
            except OSError:
                time.sleep(1)
        started = time.time()
        with gzip.open(path, "wt", encoding="utf-8") as out, ProcessPoolExecutor(max_workers=8) as pool:
            for first in range(0, len(texts), 20000):
                part = texts[first:first + 20000]
                for text, words in zip(part, pool.map(partial(best_path, url), part, chunksize=100)):
                    out.write(json.dumps({"text": text, "words": words}, ensure_ascii=False) + "\n")
                done = first + len(part)
                print(f"{path.name}: {done}/{len(texts)}  {done / (time.time() - started):.0f}/s", flush=True)
    finally:
        process.terminate()
        process.wait()


def read_words(commit, corpus):
    """{text: words} of a kept version."""
    path = CHECKPOINTS / commit / f"words_{corpus}.jsonl.gz"
    if not path.exists():
        raise SystemExit(f"{commit} is not kept: run `make` on it first ({path})")
    with gzip.open(path, "rt", encoding="utf-8") as rows:
        return {row["text"]: row["words"] for row in map(json.loads, rows)}


# --- labelled sentences -----------------------------------------------------

def labelled_sentences():
    """[{"id", "group", "text", "wrong"}]; `wrong(words)` gives the wrong words of a best path as
    {(start, end, text, "cut" | "reading" | "missing")}."""
    dictionary = json.loads((BENCH / "data" / "dictionary_words.json").read_text(encoding="utf-8"))
    found = []
    for set_name, group in JUDGED_SETS.items():
        sentences, rulings = labelled_data.judged_set(set_name, with_test_set=True)
        for packet, judged in sentences:
            found.append({
                "id": f"{set_name}/{packet['key']}",
                "group": f"{group}_{packet['split']}" if packet["split"] else group,
                "text": packet["text"],
                "wrong": lambda words, packet=packet, judged=judged, rulings=rulings:
                    wrong_judged(packet, judged, rulings, dictionary, words),
            })
    with open(BENCH / "data" / "gold_sentences.jsonl", encoding="utf-8") as rows:
        for gold in map(json.loads, rows):
            found.append({"id": f"{gold['set']}/{gold['id']}", "group": "hand_annotated", "text": gold["text"],
                          "wrong": lambda words, gold=gold: wrong_hand_annotated(gold, dictionary, words)})
    return found


def placed(text, words):
    """The words of a best path as the scorers take them; None when a word is not found in the text."""
    records = [{"text": word, "kana": readings, "seq": entries, "known": known} for word, readings, entries, known in words]
    return records if render.place_words(text, records) else None


def wrong_judged(packet, judged, rulings, dictionary, words):
    records = placed(packet["text"], words)
    if records is None:
        return set()
    scored = score_gold.score_sentence(packet, judged, records, rulings, dictionary)
    return {(word["start"], word["end"], word["text"], kind) for word, kind, _detail in scored if kind in score_gold.SCORED_KINDS}


def wrong_hand_annotated(gold, dictionary, words):
    records = placed(gold["text"], words)
    if records is None:
        return set()
    found = {(start, end, unit["surface"], "missing") for unit, (start, end) in score.missing_units(gold, {"words": records})}
    for word, checks in score.check_sentence(gold, {"words": records}, dictionary):
        found |= {(word["start"], word["end"], word["text"], kind)
                  for kind in score.SCORED_KINDS if checks.get(kind) and not checks["out_of_scope"]}
    return found


# --- the table --------------------------------------------------------------

def table_rows(kept, tags, sentences, words_of):
    """The rows of checkpoints.tsv: ichiran first, then by date.

    kept       [checkpoint.json]
    tags       {commit: tag}
    sentences  labelled_sentences()
    words_of   commit -> {text: words}
    """
    words = {checkpoint["commit"]: words_of(checkpoint["commit"]) for checkpoint in kept}
    shared = [sentence for sentence in sentences if all(sentence["text"] in found for found in words.values())]
    rows = []
    for checkpoint in sorted(kept, key=lambda item: (item["commit"] != ICHIRAN, item["made_on"])):
        commit = checkpoint["commit"]
        wrong = collections.Counter()
        for sentence in shared:
            wrong[sentence["group"]] += len(sentence["wrong"](words[commit][sentence["text"]]))
        rows.append([tags.get(commit, "-") if commit != ICHIRAN else ICHIRAN, commit, checkpoint["made_on"],
                     *(checkpoint["differ"].get(corpus, 0) for corpus in FIXTURES), len(shared),
                     *(wrong[group] for group in GROUPS)])
    return rows


def write_table():
    kept = [json.loads(path.read_text(encoding="utf-8")) for path in CHECKPOINTS.glob("*/checkpoint.json")]
    rows = table_rows(kept, tags_by_commit(), labelled_sentences(), lambda commit: read_words(commit, "labelled"))
    TABLE.write_text("".join("\t".join(map(str, row)) + "\n" for row in [COLUMNS, *rows]), encoding="utf-8")
    print(TABLE.read_text(encoding="utf-8"))


# --- comparing --------------------------------------------------------------

def shown(words):
    return [word[:2] for word in words]


def written(words):
    """[[text, reading], ...] as one line: 僕(ぼく) の(の)."""
    return " ".join(f"{text}({'/'.join(readings)})" for text, readings in shown(words))


def without_overlap(words, others):
    """The wrong words that share no character with one of `others`."""
    return {word for word in words if not any(word[0] < other[1] and other[0] < word[1] for other in others)}


def labelled_changes(sentences, old, new):
    """({group: Counter(fixed, broken, more)}, [row]) between two {text: words}; no rows for the test set.
    `more` is the wrong words of `new` minus those of `old`."""
    counts, rows = collections.defaultdict(collections.Counter), []
    for sentence in sentences:
        text = sentence["text"]
        if text not in old or text not in new or old[text] == new[text]:
            continue
        before, after = sentence["wrong"](old[text]), sentence["wrong"](new[text])
        counts[sentence["group"]]["more"] += len(after) - len(before)
        for change, words in (("fixed", without_overlap(before, after)), ("broken", without_overlap(after, before))):
            counts[sentence["group"]][change] += len(words)
            if not sentence["group"].endswith("_test"):
                rows += [{"change": change, "id": sentence["id"], "kind": kind, "word": word, "start": start,
                          "text": text, "old": written(old[text]), "new": written(new[text])}
                         for start, _end, word, kind in sorted(words)]
    return counts, rows


def corpus_changes(old, new, ichiran, test_set):
    """(Counter, [row]) of the sentences whose best path changed; sentences of `test_set` have no row."""
    counts, rows = collections.Counter(), []
    for text, words in new.items():
        if text not in old or shown(old[text]) == shown(words):
            continue
        same = {"old": shown(old[text]) == shown(ichiran[text]), "new": shown(words) == shown(ichiran[text])}
        against = "old is ichiran's" if same["old"] else "new is ichiran's" if same["new"] else "neither is ichiran's"
        counts["changed"] += 1
        counts[against] += 1
        if text not in test_set:
            rows.append({"text": text, "ichiran": against, "old": written(old[text]), "new": written(words)})
    random.Random(0).shuffle(rows)
    return counts, rows


def write_rows(path, rows):
    path.write_text("".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows), encoding="utf-8")
    print(f"  {len(rows)} rows in {path}")


# --- commands ---------------------------------------------------------------

def make(checkout, match_ichiran):
    changed = git("status", "--porcelain", "--", "kaniran-core", checkout=checkout)
    if changed:
        raise SystemExit(f"kaniran-core has changes that are not committed:\n{changed}")
    commit = ICHIRAN if match_ichiran else commit_of("HEAD", checkout)
    folder = CHECKPOINTS / commit
    folder.mkdir(parents=True, exist_ok=True)
    gate, server = build(checkout)
    differ = {} if match_ichiran else {corpus: check_ledger(gate, corpus, folder) for corpus in FIXTURES}
    write_words(server, sorted({sentence["text"] for sentence in labelled_sentences()}),
                folder / "words_labelled.jsonl.gz", match_ichiran)
    write_words(server, fixture_sentences("252k"), folder / "words_252k.jsonl.gz", match_ichiran)
    checkpoint = {"commit": commit, "made_on": datetime.date.today().isoformat(), "archive": ARCHIVE.name, "differ": differ}
    (folder / "checkpoint.json").write_text(json.dumps(checkpoint) + "\n", encoding="utf-8")
    write_table()


def compare(old_ref, new_ref):
    old, new = commit_of(old_ref), commit_of(new_ref)
    counts, rows = labelled_changes(labelled_sentences(), read_words(old, "labelled"), read_words(new, "labelled"))
    print(f"labelled words, {old_ref} -> {new_ref}")
    for group in GROUPS:
        found = counts[group]
        print(f"  {group:18} fixed {found['fixed']:5}  broken {found['broken']:5}  wrong words {found['more']:+d}")
    write_rows(CHECKPOINTS / new / f"labelled_changes_from_{old}.jsonl", rows)
    test_set = {row["text"] for row in labelled_data.rows(test_set=True)}
    counts, rows = corpus_changes(read_words(old, "252k"), read_words(new, "252k"), read_words(ICHIRAN, "252k"), test_set)
    print("252k, sentences whose best path changed: " + ", ".join(f"{name} {count}" for name, count in counts.items()))
    write_rows(CHECKPOINTS / new / f"252k_changes_from_{old}.jsonl", rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    make_parser = commands.add_parser("make")
    make_parser.add_argument("--checkout", type=Path, default=REPO)
    make_parser.add_argument("--match-ichiran", action="store_true")
    compare_parser = commands.add_parser("compare")
    compare_parser.add_argument("old")
    compare_parser.add_argument("new")
    arguments = parser.parse_args()
    if arguments.command == "make":
        make(arguments.checkout.resolve(), arguments.match_ichiran)
    else:
        compare(arguments.old, arguments.new)


if __name__ == "__main__":
    main()
