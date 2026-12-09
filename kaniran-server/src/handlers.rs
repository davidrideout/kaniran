//! Request handlers.
//!
//! Segmentation is synchronous, CPU-bound work, so it runs on the blocking
//! thread pool ([`tokio::task::spawn_blocking`]) rather than on an async
//! worker. The shared [`KaniranContext`] is an `Arc`, so each request clones
//! a refcount, not the caches.

use axum::extract::{Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::Json;

use kaniran_core::conn::kani_context::KaniranContext;
use kaniran_core::core::kani_romanize_method::KaniRomanizeMethod;
use kaniran_core::core::methods::{hepburn_traditional, RomanizationMethod};
use kaniran_core::serializers::{render, Format, V2Options};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use utoipa::{IntoParams, ToSchema};

use crate::build_info::BuildInfo;
use crate::error::{ApiError, ErrorBody};
use crate::AppState;

/// Query params (`GET`) / JSON body (`POST`) for the segment endpoint.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SegmentParams {
    /// The Japanese text to segment/romanize. Longer than the server's
    /// `KANIRAN_MAX_TEXT_BYTES` (default 16 KiB of UTF-8) → `413`.
    #[schema(example = "一覧は最高だぞ")]
    #[param(example = "一覧は最高だぞ")]
    pub text: String,
    /// Output format. One of `romanize`, `romanize-info`, `v1`, `v2`;
    /// defaults to `v2` when omitted.
    #[serde(default)]
    #[schema(example = "v2")]
    #[param(example = "v2")]
    pub format: Option<String>,
    /// Segmentation beam width; falls back to the server's configured default.
    #[serde(default)]
    #[schema(example = 5)]
    #[param(example = 5)]
    pub limit: Option<usize>,
    /// Include the `paths` array — every kept segmentation reading — in `v2`
    /// output. Defaults to `false`. `paths` renders only when `limit > 1` as
    /// well (the beam kept several readings); on its own this flag shows
    /// nothing.
    #[serde(default)]
    #[schema(example = false)]
    #[param(example = false)]
    pub include_paths: Option<bool>,
    /// Include the `entries` table (referenced dictionary entries) in `v2`
    /// output. Defaults to `true`.
    #[serde(default)]
    #[schema(example = true)]
    #[param(example = true)]
    pub include_entries: Option<bool>,
    /// Include `furigana` ruby segments on `v2` tokens and entry kanji
    /// forms. Defaults to `true`.
    #[serde(default)]
    #[schema(example = true)]
    #[param(example = true)]
    pub include_furigana: Option<bool>,
}

/// Liveness probe; the body is the build's identity.
#[utoipa::path(
    get,
    path = "/health",
    tag = "ops",
    responses((status = 200, description = "Service is up; build timestamp, commit hash, kaniran-core version", body = BuildInfo))
)]
pub async fn health() -> Json<BuildInfo> {
    Json(BuildInfo::current())
}

/// `GET /segment?text=…&format=…&limit=…`.
#[utoipa::path(
    get,
    path = "/segment",
    tag = "segment",
    params(SegmentParams),
    responses(
        (status = 200, description = "Rendered segmentation: JSON for v1/v2, plain text for romanize/romanize-info"),
        (status = 400, description = "Empty text or unknown format", body = ErrorBody),
        (status = 413, description = "Text longer than KANIRAN_MAX_TEXT_BYTES", body = ErrorBody),
    )
)]
pub async fn segment_get(
    State(state): State<AppState>,
    Query(params): Query<SegmentParams>,
) -> Result<Response, ApiError> {
    run_segment(state, params).await
}

/// `POST /segment` with a JSON `SegmentParams` body.
#[utoipa::path(
    post,
    path = "/segment",
    tag = "segment",
    request_body = SegmentParams,
    responses(
        (status = 200, description = "Rendered segmentation: JSON for v1/v2, plain text for romanize/romanize-info"),
        (status = 400, description = "Empty text or unknown format", body = ErrorBody),
        (status = 413, description = "Text longer than KANIRAN_MAX_TEXT_BYTES", body = ErrorBody),
        (status = 422, description = "Malformed JSON body"),
    )
)]
pub async fn segment_post(
    State(state): State<AppState>,
    Json(params): Json<SegmentParams>,
) -> Result<Response, ApiError> {
    run_segment(state, params).await
}

/// Shared body for both segment routes: validate, run the pipeline off the
/// async runtime, and tag the response content type by format.
async fn run_segment(state: AppState, params: SegmentParams) -> Result<Response, ApiError> {
    check_text_present(&params.text)?;
    check_text_size(&params.text, state.max_text_bytes)?;
    let settings = RenderSettings::resolve(
        params.format.as_deref(),
        params.limit,
        params.include_paths,
        params.include_entries,
        params.include_furigana,
        state.default_limit,
    )?;
    let ctx = state.ctx.clone();
    let text = params.text;

    // render() is sync and CPU-bound; keep it off the async workers
    let rendered = tokio::task::spawn_blocking(move || settings.render(&ctx, &text))
        .await
        .map_err(|join_err| ApiError::Internal(join_err.to_string()))?
        .map_err(ApiError::Render)?;

    let content_type = if is_json(settings.format) {
        "application/json"
    } else {
        "text/plain; charset=utf-8"
    };
    Ok(([(CONTENT_TYPE, content_type)], rendered).into_response())
}

/// JSON body for `POST /segment/bulk`: several texts, one set of options.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkSegmentParams {
    /// The texts to segment/romanize, each rendered as `POST /segment`
    /// renders it. Results come back in this order. At most
    /// `KANIRAN_MAX_BULK_TEXTS` texts (default 1,000) and
    /// `KANIRAN_MAX_BULK_BYTES` bytes of UTF-8 in all (default 32 KiB),
    /// else `413`. An empty text, or one longer than
    /// `KANIRAN_MAX_TEXT_BYTES`, gets an `error` result.
    #[schema(example = json!(["見えるものがあるんだよ", "自分らしさってなんだろう"]))]
    pub texts: Vec<String>,
    /// Output format for every text. One of `romanize`, `romanize-info`,
    /// `v1`, `v2`; defaults to `v2` when omitted.
    #[serde(default)]
    #[schema(example = "v2")]
    pub format: Option<String>,
    /// Segmentation beam width; falls back to the server's configured default.
    #[serde(default)]
    #[schema(example = 5)]
    pub limit: Option<usize>,
    /// Include the `paths` array in `v2` output. Defaults to `false`.
    #[serde(default)]
    #[schema(example = false)]
    pub include_paths: Option<bool>,
    /// Include the `entries` table in `v2` output. Defaults to `true`.
    #[serde(default)]
    #[schema(example = true)]
    pub include_entries: Option<bool>,
    /// Include `furigana` ruby segments in `v2` output. Defaults to `true`.
    #[serde(default)]
    #[schema(example = true)]
    pub include_furigana: Option<bool>,
}

/// One text's result in a bulk response: `output` or `error`.
#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum BulkSegmentResult {
    /// The rendered text. `v1`/`v2`: the JSON document `POST /segment`
    /// returns. `romanize`/`romanize-info`: that text as a JSON string.
    Output {
        #[schema(value_type = serde_json::Value)]
        output: Box<RawValue>,
    },
    /// Why this text was not rendered.
    /// Example: `` `text` must not be empty ``.
    Error { error: String },
}

/// `POST /segment/bulk` response body.
#[derive(Debug, Serialize, ToSchema)]
pub struct BulkSegmentResponse {
    /// One result per input text, in input order.
    pub results: Vec<BulkSegmentResult>,
}

/// `POST /segment/bulk` with a JSON `BulkSegmentParams` body.
#[utoipa::path(
    post,
    path = "/segment/bulk",
    tag = "segment",
    request_body = BulkSegmentParams,
    responses(
        (status = 200, description = "One result per text, in input order", body = BulkSegmentResponse),
        (status = 400, description = "Empty texts list or unknown format", body = ErrorBody),
        (status = 413, description = "More texts than KANIRAN_MAX_BULK_TEXTS, or more bytes than KANIRAN_MAX_BULK_BYTES", body = ErrorBody),
        (status = 422, description = "Malformed JSON body"),
    )
)]
pub async fn segment_bulk(
    State(state): State<AppState>,
    Json(params): Json<BulkSegmentParams>,
) -> Result<Json<BulkSegmentResponse>, ApiError> {
    check_bulk_size(&params.texts, state.max_bulk_texts, state.max_bulk_bytes)?;
    let settings = RenderSettings::resolve(
        params.format.as_deref(),
        params.limit,
        params.include_paths,
        params.include_entries,
        params.include_furigana,
        state.default_limit,
    )?;
    let ctx = state.ctx.clone();
    let max_text_bytes = state.max_text_bytes;
    let texts = params.texts;

    // One blocking task for the whole batch; texts render one after another
    let results = tokio::task::spawn_blocking(move || {
        texts
            .iter()
            .map(|text| bulk_result(&ctx, text, settings, max_text_bytes))
            .collect()
    })
    .await
    .map_err(|join_err| ApiError::Internal(join_err.to_string()))?;
    Ok(Json(BulkSegmentResponse { results }))
}

/// One text of a bulk request → its result. Rejections a single
/// `/segment` request answers with a status become an `error` result.
fn bulk_result(
    ctx: &KaniranContext,
    text: &str,
    settings: RenderSettings,
    max_text_bytes: usize,
) -> BulkSegmentResult {
    let output = check_text_present(text)
        .and_then(|()| check_text_size(text, max_text_bytes))
        .and_then(|()| settings.render(ctx, text).map_err(ApiError::Render))
        .and_then(|rendered| raw_output(rendered, settings.format));
    match output {
        Ok(output) => BulkSegmentResult::Output { output },
        Err(error) => BulkSegmentResult::Error {
            error: error.to_string(),
        },
    }
}

/// Rendered text → JSON value for a bulk result: `v1`/`v2` documents as
/// they are, plain-text formats as a JSON string.
fn raw_output(rendered: String, format: Format) -> Result<Box<RawValue>, ApiError> {
    let raw = if is_json(format) {
        RawValue::from_string(rendered)
    } else {
        serde_json::value::to_raw_value(&rendered)
    };
    raw.map_err(|err| ApiError::Internal(format!("rendered output is not JSON: {err}")))
}

/// Format, beam width and `v2` sections for a request, server defaults
/// applied.
#[derive(Debug, Clone, Copy)]
struct RenderSettings {
    format: Format,
    limit: usize,
    options: V2Options,
}

impl RenderSettings {
    /// Request fields → settings. Unknown `format` → `400`.
    fn resolve(
        format: Option<&str>,
        limit: Option<usize>,
        include_paths: Option<bool>,
        include_entries: Option<bool>,
        include_furigana: Option<bool>,
        default_limit: usize,
    ) -> Result<Self, ApiError> {
        Ok(Self {
            format: parse_format(format)?,
            limit: limit.unwrap_or(default_limit),
            options: V2Options {
                include_paths: include_paths.unwrap_or(false),
                include_entries: include_entries.unwrap_or(true),
                include_furigana: include_furigana.unwrap_or(true),
            },
        })
    }

    /// Render `text` with traditional Hepburn. The error is flattened to a
    /// String: `Box<dyn Error>` is not `Send`.
    fn render(self, ctx: &KaniranContext, text: &str) -> Result<String, String> {
        let method = KaniRomanizeMethod::Method(RomanizationMethod::TraditionalHepburn(
            hepburn_traditional(),
        ));
        render(ctx, text, method, self.format, self.limit, self.options)
            .map_err(|err| err.to_string())
    }
}

/// Reject empty or whitespace-only `text` with a `400`.
fn check_text_present(text: &str) -> Result<(), ApiError> {
    if text.trim().is_empty() {
        return Err(ApiError::BadRequest("`text` must not be empty".to_owned()));
    }
    Ok(())
}

/// Reject a bulk request with no texts (`400`), more than `max_texts`
/// texts (`413`), or more than `max_bytes` UTF-8 bytes summed over all
/// texts (`413`).
fn check_bulk_size(texts: &[String], max_texts: usize, max_bytes: usize) -> Result<(), ApiError> {
    if texts.is_empty() {
        return Err(ApiError::BadRequest("`texts` must not be empty".to_owned()));
    }
    if texts.len() > max_texts {
        return Err(ApiError::PayloadTooLarge(format!(
            "`texts` holds {} texts; the server accepts at most {max_texts} (KANIRAN_MAX_BULK_TEXTS)",
            texts.len()
        )));
    }
    let total_bytes: usize = texts.iter().map(String::len).sum();
    if total_bytes > max_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "`texts` total {total_bytes} bytes; the server accepts at most {max_bytes} (KANIRAN_MAX_BULK_BYTES)"
        )));
    }
    Ok(())
}

/// Map a format string to [`Format`]; `None`/empty defaults to `v2`.
fn parse_format(raw: Option<&str>) -> Result<Format, ApiError> {
    let Some(name) = raw.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(Format::V2);
    };
    match name.to_ascii_lowercase().as_str() {
        "romanize" | "romaji" => Ok(Format::Romanize),
        "romanize-info" | "info" => Ok(Format::RomanizeInfo),
        "v1" | "full" => Ok(Format::V1),
        "v2" => Ok(Format::V2),
        other => Err(ApiError::BadRequest(format!(
            "unknown format `{other}` (expected: romanize, romanize-info, v1, v2)"
        ))),
    }
}

/// Reject `text` longer than `max_bytes` (UTF-8 length) with a `413`
/// naming both sizes.
fn check_text_size(text: &str, max_bytes: usize) -> Result<(), ApiError> {
    if text.len() > max_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "`text` is {} bytes; the server accepts at most {max_bytes} (KANIRAN_MAX_TEXT_BYTES)",
            text.len()
        )));
    }
    Ok(())
}

/// Whether a format renders JSON (vs. plain text), used to set the
/// response content type.
fn is_json(format: Format) -> bool {
    matches!(format, Format::V1 | Format::V2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{shared_ctx, test_state};

    #[test]
    fn parse_format_defaults_to_v2() {
        assert!(matches!(parse_format(None), Ok(Format::V2)));
        assert!(matches!(parse_format(Some("  ")), Ok(Format::V2)));
    }

    #[test]
    fn parse_format_is_case_and_alias_tolerant() {
        assert!(matches!(parse_format(Some("V1")), Ok(Format::V1)));
        assert!(matches!(parse_format(Some("full")), Ok(Format::V1)));
        assert!(matches!(parse_format(Some("romaji")), Ok(Format::Romanize)));
    }

    #[test]
    fn parse_format_rejects_unknown_including_dropped_v2_minimal() {
        assert!(matches!(parse_format(Some("v3")), Err(ApiError::BadRequest(_))));
        assert!(matches!(
            parse_format(Some("v2-minimal")),
            Err(ApiError::BadRequest(_))
        ));
    }

    #[test]
    fn text_size_limit_counts_utf8_bytes() {
        // 一覧は最高だぞ is 7 characters, 21 bytes of UTF-8.
        assert!(check_text_size("一覧は最高だぞ", 21).is_ok());
        assert!(matches!(
            check_text_size("一覧は最高だぞ", 20),
            Err(ApiError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn json_formats_are_tagged() {
        assert!(is_json(Format::V2));
        assert!(!is_json(Format::Romanize));
    }

    // Dialogue lines from Barakamon episode 1's subtitles.
    // 見えるものがあるんだよ: 11 characters, 33 bytes of UTF-8.
    // 自分らしさってなんだろう: 12 characters, 36 bytes of UTF-8.
    const SEEN: &str = "見えるものがあるんだよ";
    const SELF: &str = "自分らしさってなんだろう";
    const PASSING: &str = "すれ違う　手をつなぐ";

    fn owned(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    fn settings(format: &str) -> RenderSettings {
        RenderSettings::resolve(Some(format), None, None, None, None, 5).expect("known format")
    }

    fn output_text(result: &BulkSegmentResult) -> &str {
        match result {
            BulkSegmentResult::Output { output } => output.get(),
            BulkSegmentResult::Error { error } => panic!("expected output, got error `{error}`"),
        }
    }

    fn error_text(result: &BulkSegmentResult) -> &str {
        match result {
            BulkSegmentResult::Error { error } => error,
            BulkSegmentResult::Output { output } => panic!("expected error, got output {}", output.get()),
        }
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        serde_json::from_slice(&bytes).expect("JSON body")
    }

    #[test]
    fn bulk_size_rejects_an_empty_list() {
        assert!(matches!(
            check_bulk_size(&[], 1_000, 32_768),
            Err(ApiError::BadRequest(_))
        ));
    }

    #[test]
    fn bulk_size_counts_texts() {
        let texts = owned(&[SEEN, SELF]);
        assert!(check_bulk_size(&texts, 2, 32_768).is_ok());
        assert!(matches!(
            check_bulk_size(&texts, 1, 32_768),
            Err(ApiError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn bulk_size_sums_bytes_over_all_texts() {
        // 33 + 36 = 69 bytes; each text alone is under 68.
        let texts = owned(&[SEEN, SELF]);
        assert!(check_bulk_size(&texts, 1_000, 69).is_ok());
        assert!(matches!(
            check_bulk_size(&texts, 1_000, 68),
            Err(ApiError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn render_settings_apply_defaults_and_overrides() {
        let defaults = RenderSettings::resolve(None, None, None, None, None, 5).expect("defaults");
        assert!(matches!(defaults.format, Format::V2));
        assert_eq!(defaults.limit, 5);
        assert!(!defaults.options.include_paths);
        assert!(defaults.options.include_entries);
        assert!(defaults.options.include_furigana);

        let chosen =
            RenderSettings::resolve(Some("romaji"), Some(1), Some(true), Some(false), Some(false), 5)
                .expect("known format");
        assert!(matches!(chosen.format, Format::Romanize));
        assert_eq!(chosen.limit, 1);
        assert!(chosen.options.include_paths);
        assert!(!chosen.options.include_entries);
        assert!(!chosen.options.include_furigana);

        assert!(matches!(
            RenderSettings::resolve(Some("v9"), None, None, None, None, 5),
            Err(ApiError::BadRequest(_))
        ));
    }

    #[test]
    fn bulk_v2_output_is_the_single_render_document() {
        let ctx = shared_ctx();
        let settings = settings("v2");
        for text in [SEEN, SELF, PASSING] {
            let result = bulk_result(&ctx, text, settings, 16_384);
            let single = settings.render(&ctx, text).expect("render");
            assert_eq!(output_text(&result), single, "{text}");
        }
    }

    #[test]
    fn bulk_v1_output_is_the_single_render_document() {
        let ctx = shared_ctx();
        let settings = settings("v1");
        let result = bulk_result(&ctx, SEEN, settings, 16_384);
        assert_eq!(output_text(&result), settings.render(&ctx, SEEN).expect("render"));
    }

    #[test]
    fn bulk_plain_text_formats_become_json_strings() {
        let ctx = shared_ctx();
        for format in ["romanize", "romanize-info"] {
            let settings = settings(format);
            let result = bulk_result(&ctx, SELF, settings, 16_384);
            let single = settings.render(&ctx, SELF).expect("render");
            let decoded: String =
                serde_json::from_str(output_text(&result)).expect("output is a JSON string");
            assert_eq!(decoded, single, "{format}");
        }
    }

    #[test]
    fn bulk_empty_and_whitespace_texts_get_errors() {
        let ctx = shared_ctx();
        let settings = settings("v2");
        // "　" is an ideographic space, as in すれ違う　手をつなぐ.
        for text in ["", " ", "　"] {
            let result = bulk_result(&ctx, text, settings, 16_384);
            assert_eq!(error_text(&result), "`text` must not be empty", "{text:?}");
        }
    }

    #[test]
    fn bulk_text_over_the_size_limit_gets_an_error() {
        let ctx = shared_ctx();
        let settings = settings("v2");
        assert!(matches!(
            bulk_result(&ctx, SEEN, settings, 33),
            BulkSegmentResult::Output { .. }
        ));
        assert_eq!(
            error_text(&bulk_result(&ctx, SELF, settings, 33)),
            "`text` is 36 bytes; the server accepts at most 33 (KANIRAN_MAX_TEXT_BYTES)"
        );
    }

    #[tokio::test]
    async fn bulk_route_keeps_order_and_reports_bad_texts_in_place() {
        let mut state = test_state();
        state.max_text_bytes = 33;
        let params = BulkSegmentParams {
            texts: owned(&[SEEN, "", SELF, PASSING]),
            format: Some("v2".to_owned()),
            limit: None,
            include_paths: None,
            include_entries: Some(false),
            include_furigana: Some(false),
        };
        let response = segment_bulk(State(state), Json(params))
            .await
            .expect("200")
            .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = body_json(response).await;
        let results = body["results"].as_array().expect("results array");
        assert_eq!(results.len(), 4);
        assert_eq!(results[0]["output"]["text"], SEEN);
        assert!(results[0]["output"].get("entries").is_none());
        assert_eq!(results[1], serde_json::json!({"error": "`text` must not be empty"}));
        assert_eq!(
            results[2],
            serde_json::json!({"error": "`text` is 36 bytes; the server accepts at most 33 (KANIRAN_MAX_TEXT_BYTES)"})
        );
        assert_eq!(results[3]["output"]["text"], PASSING);
    }

    #[tokio::test]
    async fn bulk_route_rejects_whole_requests() {
        let request = |texts: &[&str], format: &str| BulkSegmentParams {
            texts: owned(texts),
            format: Some(format.to_owned()),
            limit: None,
            include_paths: None,
            include_entries: None,
            include_furigana: None,
        };
        let mut few_texts = test_state();
        few_texts.max_bulk_texts = 1;
        let mut few_bytes = test_state();
        few_bytes.max_bulk_bytes = 68;

        let cases = [
            (test_state(), request(&[], "v2"), 400, "`texts` must not be empty"),
            (
                test_state(),
                request(&[SEEN], "v9"),
                400,
                "unknown format `v9` (expected: romanize, romanize-info, v1, v2)",
            ),
            (
                few_texts,
                request(&[SEEN, SELF], "v2"),
                413,
                "`texts` holds 2 texts; the server accepts at most 1 (KANIRAN_MAX_BULK_TEXTS)",
            ),
            (
                few_bytes,
                request(&[SEEN, SELF], "v2"),
                413,
                "`texts` total 69 bytes; the server accepts at most 68 (KANIRAN_MAX_BULK_BYTES)",
            ),
        ];
        for (state, params, status, message) in cases {
            let response = segment_bulk(State(state), Json(params))
                .await
                .expect_err("rejected")
                .into_response();
            assert_eq!(response.status().as_u16(), status, "{message}");
            assert_eq!(body_json(response).await, serde_json::json!({"error": message}));
        }
    }

    #[tokio::test]
    async fn single_route_still_renders_and_tags_content_type() {
        let ctx = shared_ctx();
        for (format, content_type) in [
            ("v2", "application/json"),
            ("romanize", "text/plain; charset=utf-8"),
        ] {
            let params = SegmentParams {
                text: SELF.to_owned(),
                format: Some(format.to_owned()),
                limit: None,
                include_paths: None,
                include_entries: None,
                include_furigana: None,
            };
            let response = run_segment(test_state(), params).await.expect("200");
            assert_eq!(response.headers()[CONTENT_TYPE], content_type);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("read body");
            let single = settings(format).render(&ctx, SELF).expect("render");
            assert_eq!(std::str::from_utf8(&bytes).expect("UTF-8"), single);
        }
    }

    #[tokio::test]
    async fn health_reports_build_identity_as_json() {
        let response = health().await.into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
        let current = BuildInfo::current();
        assert_eq!(
            body_json(response).await,
            serde_json::json!({
                "build_timestamp": current.build_timestamp,
                "commit_hash": current.commit_hash,
                "kaniran_core_version": env!("CARGO_PKG_VERSION"),
            })
        );
    }

    #[tokio::test]
    async fn single_route_still_rejects_empty_text() {
        let params = SegmentParams {
            text: "　".to_owned(),
            format: None,
            limit: None,
            include_paths: None,
            include_entries: None,
            include_furigana: None,
        };
        let response = run_segment(test_state(), params)
            .await
            .expect_err("rejected")
            .into_response();
        assert_eq!(response.status().as_u16(), 400);
        assert_eq!(
            body_json(response).await,
            serde_json::json!({"error": "`text` must not be empty"})
        );
    }
}
