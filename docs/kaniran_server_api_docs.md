# kaniran-server HTTP API

An axum HTTP service over the kaniran segmentation/romanization pipeline.
The dictionary is a memory-mapped rkyv snapshot, loaded once at startup;
requests run on the blocking thread pool. All responses below are real server
output.

## Running

```sh
DATABASE_URL=memory:///abs/path/to/snapshot.rkyv ./kaniran-server
```

| Env var | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | *(required)* | rkyv snapshot URL, `memory://<path>.rkyv` |
| `KANIRAN_HTTP_HOST` | `0.0.0.0` | Bind interface (`127.0.0.1` for loopback-only) |
| `KANIRAN_HTTP_PORT` | `3000` | Bind port |
| `KANIRAN_DEFAULT_LIMIT` | `5` | Beam width when a request omits `limit` |
| `KANIRAN_LOG` | `info` | `tracing` filter when `RUST_LOG` is unset |
| `KANIRAN_MAX_TEXT_BYTES` | `16384` | Largest `text` accepted, in UTF-8 bytes (16 KiB ≈ 5,400 Japanese characters); longer → `413`. Pipeline heap grows with input length, about 4 KB per input byte for `v1` at beam width 5, so this bounds per-request memory |
| `KANIRAN_MAX_BULK_TEXTS` | `1000` | Most texts in one `/segment/bulk` request; more → `413`. An anime subtitle file averages 732 dialogue lines (6,754 files, measured 2026-12-07) |
| `KANIRAN_MAX_BULK_BYTES` | `32768` | Most UTF-8 bytes summed over one `/segment/bulk` request's texts; more → `413`. An anime subtitle file averages 24 KB of dialogue (same files) |

### Docker image

Everything added to the image is under `/code`: the server at
`/code/kaniran-server` and the FST archive at `/code/kaniran.rkyv`, where
`DATABASE_URL` points:

```sh
docker run --rm -p 3000:3000 ghcr.io/davidrideout/kaniran-server:latest
```

Build and push (linux/amd64, tagged `:<commit>` and `:latest`; needs
`docker login ghcr.io`):

```sh
KANIRAN_FST_RKYV=/abs/path/to/kaniran_jmdict_2026_12_09_fst.rkyv \
  make kaniran-server-build-and-push
```

## Endpoints

| Method + path | Purpose |
|---|---|
| `GET /health` | Liveness probe; build timestamp, commit hash, kaniran-core version |
| `GET /segment` | Segment/romanize; parameters as query string |
| `POST /segment` | Same, parameters as a JSON body |
| `POST /segment/bulk` | Many texts in one request, one result per text |
| `GET /docs` | Swagger UI (interactive, try-it-out) |
| `GET /api-docs/openapi.json` | Raw OpenAPI spec backing `/docs` |

## `GET /health`

```
$ curl http://127.0.0.1:3000/health
{"build_timestamp":"2026-12-08T05:00:35Z","commit_hash":"964bce7b-dirty","kaniran_core_version":"0.3.0"}
```

| Field | Meaning |
|---|---|
| `build_timestamp` | UTC build time, ISO 8601 |
| `commit_hash` | Short commit hash the binary was built from; `-dirty` suffix when the tree had uncommitted changes |
| `kaniran_core_version` | kaniran-core crate version |

`build_timestamp` and `commit_hash` are compiled in from `KANIRAN_BUILD_TIMESTAMP` /
`KANIRAN_GIT_COMMIT` (the Makefile sets both); a plain `cargo build` reports
`unknown` for each.

## `GET /segment` / `POST /segment`

Both routes take the same parameters — query string on `GET`, JSON body on
`POST`:

```sh
curl 'http://127.0.0.1:3000/segment?text=食べたい&format=v2&limit=1'
curl -X POST http://127.0.0.1:3000/segment \
     -H 'Content-Type: application/json' \
     -d '{"text": "食べたい", "format": "v2", "limit": 1}'
```

| Parameter | Type | Default | Meaning |
|---|---|---|---|
| `text` | string | *(required)* | Japanese text to process. Empty/whitespace → `400`; longer than `KANIRAN_MAX_TEXT_BYTES` → `413` |
| `format` | string | `v2` | One of `romanize`, `romanize-info`, `v1`, `v2`; aliases `romaji`, `info`, `full`. Unknown → `400` |
| `limit` | integer | server default (`5`) | Segmentation beam width; affects the JSON formats only |
| `include_paths` | boolean | `false` | Add the `paths` array (every kept reading) to `v2` |
| `include_entries` | boolean | `true` | Include the `entries` table in `v2`; `false` keeps tokens at full detail but drops the dictionary table |
| `include_furigana` | boolean | `true` | Include `furigana` ruby segments on `v2` tokens and entry kanji forms |

`Content-Type` of the response follows the format: `application/json` for
`v1` / `v2`, `text/plain; charset=utf-8` for `romanize` / `romanize-info`.

**`include_paths` and `limit` work together.** `limit` sets how many
readings the search *keeps*; `include_paths` makes the kept readings
*visible* as the `paths` array. `paths` renders only when both hold —
`include_paths=true` and `limit > 1` — and the input is genuinely
ambiguous. Raising `limit` alone changes nothing visible (the beam runs
wider but only the winner is rendered), and same-span dictionary ties
(`alternatives` on a token) appear at any `limit` with no flags.

### `format=romanize` — plain romaji

```
$ curl '…/segment?text=一覧は最高だぞ&format=romanize'
ichiran wa saikō da zo
```

### `format=romanize-info` — romaji plus a dictionary trailer

Human-readable text, not meant for parsing:

```
$ curl '…/segment?text=食べたい&format=romanize-info'
tabetai

* tabetai  食べたい 【たべたい】 Compound word: 食べ + たい
 * 食べ 【たべ】
[ Conjugation: [v1] Continuative (~i)
  食べる 【たべる】 : to eat ]
 * たい  [suffix]: want to... / would like to...
```

### `format=v1` — ichiran-compatible nested JSON

Positional arrays, synthetic conjugation ids, recursive `conj`/`via` — for
compatibility with existing ichiran tooling only. See
[`output_formats.md`](./output_formats.md) for the shape.

```
$ curl '…/segment?text=橋&format=v1&limit=1'
[[[[["hashi",{"reading":"橋 【はし】","text":"橋","kana":"はし","score":21,"seq":1237410,"gloss":[{"pos":"[n]","gloss":"bridge"}],"conj":[]},[]]],21]]]
```

### `format=v2` — tokens + entries JSON

The structured format for new consumers: flat `tokens` (verbatim input
slices, in order) referencing a dictionary `entries` table by JMdict sequence
number. Field-level reference in [`output_formats.md`](./output_formats.md).
Absent fields mean null/empty/false.

`GET /segment?text=食べたい&format=v2&limit=1` (pretty-printed):

```json
{
  "text": "食べたい",
  "romanization": "tabetai",
  "score": 378,
  "tokens": [
    {
      "text": "食べ",
      "reading": "たべ",
      "romanization": "tabe",
      "furigana": [
        {
          "text": "食",
          "reading": "た"
        },
        {
          "text": "べ"
        }
      ],
      "entry": 1358280,
      "score": 378,
      "conjugation": [
        {
          "entry": 1358280,
          "steps": [
            {
              "form": "Continuative (~i)",
              "pos": "v1"
            }
          ],
          "base_form": "食べる",
          "base_reading": "たべる",
          "description": "Continuative (~i)"
        }
      ],
      "compound": 1
    },
    {
      "text": "たい",
      "reading": "たい",
      "romanization": "tai",
      "entry": 2017560,
      "score": 378,
      "compound": 1,
      "suffix": {
        "class": "tai",
        "description": "want to... / would like to..."
      }
    }
  ],
  "entries": {
    "1358280": {
      "kanji": [
        {
          "text": "食べる",
          "common": 25,
          "tags": [
            "ichi1",
            "news2",
            "nf25"
          ],
          "furigana": [
            {
              "text": "食",
              "reading": "た"
            },
            {
              "text": "べる"
            }
          ]
        },
        {
          "text": "喰べる",
          "furigana": [
            {
              "text": "喰",
              "reading": "た"
            },
            {
              "text": "べる"
            }
          ]
        }
      ],
      "kana": [
        {
          "text": "たべる",
          "common": 25,
          "tags": [
            "ichi1",
            "news2",
            "nf25"
          ]
        }
      ],
      "senses": [
        {
          "pos": [
            "v1",
            "vt"
          ],
          "gloss": [
            "to eat"
          ]
        },
        {
          "pos": [
            "v1",
            "vt"
          ],
          "gloss": [
            "to live on (e.g. a salary)",
            "to live off",
            "to subsist on"
          ]
        }
      ]
    },
    "2017560": {
      "kana": [
        {
          "text": "たい",
          "common": 0,
          "tags": [
            "spec1"
          ]
        },
        {
          "text": "ったい"
        }
      ],
      "senses": [
        {
          "pos": [
            "aux-adj",
            "adj-i"
          ],
          "gloss": [
            "want to do ...",
            "would like to do ..."
          ],
          "info": "after the -masu stem of a verb"
        },
        {
          "pos": [
            "suf",
            "adj-i"
          ],
          "gloss": [
            "very ..."
          ],
          "info": "after a noun or the -masu stem of a verb; also ったい"
        }
      ]
    }
  }
}
```

## `POST /segment/bulk`

Many texts in one request: a list `texts` in place of `text`, and the same
`format`, `limit`, `include_paths`, `include_entries` and `include_furigana`
as `/segment`, applied to every text. The texts render one after another on
one blocking thread.

| Parameter | Type | Default | Meaning |
|---|---|---|---|
| `texts` | array of strings | *(required)* | The texts. Empty list → `400`; more than `KANIRAN_MAX_BULK_TEXTS` texts, or more than `KANIRAN_MAX_BULK_BYTES` bytes in all → `413` |
| `format`, `limit`, `include_*` | | | As for `/segment` |

The response is always `application/json`: `results` holds one entry per
text, in input order. A text that renders gets `{"output": …}`: the JSON
document `/segment` returns for `v1` / `v2`, or that text as a JSON string for
`romanize` / `romanize-info`. A text `/segment` would reject, empty or longer
than `KANIRAN_MAX_TEXT_BYTES`, or one whose rendering fails, gets
`{"error": "<message>"}` in its place; the others still render.

```
$ curl -X POST …/segment/bulk -H 'Content-Type: application/json' \
       -d '{"texts": ["見えるものがあるんだよ", "", "自分らしさってなんだろう"], "format": "romanize"}'
{"results":[{"output":"mieru monogaaru n da yo"},{"error":"`text` must not be empty"},{"output":"jibunrashisa ttena n darō"}]}
```

`v2` without the entries table and furigana, at `limit=1`:

```
$ curl -X POST …/segment/bulk -H 'Content-Type: application/json' \
       -d '{"texts": ["食べたい", "　"], "format": "v2", "limit": 1, "include_entries": false, "include_furigana": false}'
{"results":[{"output":{"text":"食べたい","romanization":"tabetai","score":378,"tokens":[{"text":"食べ","reading":"たべ","romanization":"tabe","entry":1358280,"score":378,"conjugation":[{"entry":1358280,"steps":[{"form":"Continuative (~i)","pos":"v1"}],"base_form":"食べる","base_reading":"たべる","description":"Continuative (~i)"}],"compound":1},{"text":"たい","reading":"たい","romanization":"tai","entry":2017560,"score":378,"compound":1,"suffix":{"class":"tai","description":"want to... / would like to..."}}]}},{"error":"`text` must not be empty"}]}
```

## Errors

JSON body `{"error": "<message>"}` with the status code:

| Status | When |
|---|---|
| `400` | Empty `text` or `texts`, or unknown `format` |
| `413` | `text` longer than `KANIRAN_MAX_TEXT_BYTES`; `texts` over `KANIRAN_MAX_BULK_TEXTS` or `KANIRAN_MAX_BULK_BYTES` |
| `422` | Malformed JSON body on `POST` |
| `500` | Internal pipeline error |

```
$ curl '…/segment?text='
{"error":"`text` must not be empty"}                                        # 400
$ curl '…/segment?text=あ&format=v9'
{"error":"unknown format `v9` (expected: romanize, romanize-info, v1, v2)"}  # 400
```

## `/docs` — interactive documentation

Swagger UI for the whole API is served at **`/docs`**, generated from the
handler annotations at build time and backed by the raw OpenAPI spec at
`/api-docs/openapi.json`. Use it to try requests from the browser.
