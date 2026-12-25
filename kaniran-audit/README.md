# kaniran-audit

Internal tooling. **If you just want to use kaniran, you can ignore this crate** — see the top-level [README](../README.md).

This crate exists for bulk correctness auditing of `kaniran-core`. It holds one small binary per ported function that replays a large corpus of recorded `(input, output)` fixtures from the original ichiran and checks that kaniran produces byte-identical results.

It is not a library, not part of the public API, and not needed to build or run kaniran. The fixtures it replays are generated separately and kept out of the repo.

Each binary lives at `audit/<module>/<function>_test.rs` and is run by hand against a fixture file, e.g.:

```sh
cargo run -p kaniran-audit --bin <function>_test -- --path <fixtures>.parquet
```

## Divergence ledger

`cli_full_test` compares whole-sentence output with ichiran's. Where kaniran differs from ichiran on purpose, the sentence is listed in the ledger, `<fixture file stem>.ledger.tsv` next to the fixture file (so under `corpus/`, which git ignores):

```
sentence            bugs      output
0001334caca92e42    B16,B02   d2754f3cbcf700d1
```

- `sentence`: first 8 bytes of the SHA-256 of the sentence, in hex
- `bugs`: ids of the changes that moved this sentence away from ichiran
- `output`: first 8 bytes of the SHA-256 of the approved kaniran output

A listed sentence must produce the approved output. Every other sentence must equal ichiran's stored output. The file holds hashes only.

```sh
# check
cargo run -p kaniran-audit --features rkyv --bin cli_full_test -- --path <cli_full>.parquet
# rewrite the ledger after an approved change; new and changed rows get the id
cargo run -p kaniran-audit --features rkyv --bin cli_full_test -- --path <cli_full>.parquet --write-ledger <bug id>
# another ledger file
... --ledger <path>
# ichiran's output: every fix off, no ledger, every sentence must equal ichiran's
MATCH_ICHIRAN=true cargo run -p kaniran-audit --features rkyv --bin cli_full_test -- --path <cli_full>.parquet
```

Under `MATCH_ICHIRAN=true` (or `match_ichiran = true` in `kaniran.toml`) the ledger is not read, ichiran's stored output is compared as stored, and `--write-ledger` is refused.

## Checkpoints

A checkpoint keeps what one version gives, so later versions can be compared with it: both ledgers and the best path of every sentence of the 252k and of the labelled sets. `checkpoint.py` makes and compares them. They are in `corpus/checkpoints/`, which git ignores; `checkpoints.tsv`, one row per version, is in git.

```sh
# 1. commit the change, read the sentences it changes, then approve them in both ledgers
cargo run -p kaniran-audit --profile testing --features rkyv --bin cli_full_test -- --path <cli_full>.parquet --write-ledger <commit>
# 2. keep the version (HEAD; --checkout <dir> for a checkout of another one)
python -I kaniran-audit/checkpoint.py make
# 3. what got better and what got worse
python -I kaniran-audit/checkpoint.py compare 0.5.0 HEAD
```

A version is named by the last commit that changed `kaniran-core`, so a tag or a later commit that leaves `kaniran-core` alone finds the same checkpoint. `ichiran` is kaniran's output under the `match_ichiran` setting (`make --match-ichiran`).

Columns of `checkpoints.tsv`:

- `version`, `commit`, `made_on`: the tag (`-` before there is one), the commit, the day of the checkpoint
- `differ_252k`, `differ_1_5m`: sentences in the ledger, out of 252,342 and 1,497,263. Any difference in the five best paths counts, so this says how far kaniran is from ichiran and nothing about right or wrong
- `labelled_sentences`: sentences scored
- `mixed_1000` to `hand_annotated`: wrong words in each labelled set. `make` scores every version again with the labels of that day, so the rows can be compared with each other

`compare` prints, for each labelled set, the words fixed (wrong before, nothing wrong there now) and broken (the other way round), and writes two files in the folder of the newer version: every fixed and broken word, and the changed sentences of the 252k in random order, so the first 200 are a sample to read. Sentences of the labelled test set are counted and never written.

A labelled word counts as wrong until its cut has been ruled on, so a version whose new cuts have not been ruled on yet can look worse than it is.

Needs Python with pyarrow, and the corpus files. Tests: `python -I kaniran-audit/test_checkpoint.py`.
