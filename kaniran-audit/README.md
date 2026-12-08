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
