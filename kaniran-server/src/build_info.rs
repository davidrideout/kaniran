//! Build identity reported by `GET /health`.
//!
//! Commit and timestamp are read at compile time from `KANIRAN_GIT_COMMIT`
//! and `KANIRAN_BUILD_TIMESTAMP` (the Makefile passes both as Docker build
//! args); a build without them reports `unknown`.

use serde::Serialize;
use utoipa::ToSchema;

/// Reported for a stamp the build did not set, or set empty.
pub const UNKNOWN_STAMP: &str = "unknown";

/// kaniran-core's crate version. Read from this crate's own
/// `CARGO_PKG_VERSION`: both crates take `version.workspace = true`.
/// Sync: `kaniran-core/Cargo.toml`.
pub const KANIRAN_CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// `GET /health` body: the build's identity, fixed at compile time.
///
/// ```json
/// {"build_timestamp": "2026-12-07T21:30:00Z", "commit_hash": "964bce7b", "kaniran_core_version": "0.3.0"}
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct BuildInfo {
    /// UTC build time, ISO 8601 (`2026-12-07T21:30:00Z`); `unknown` when
    /// unstamped.
    #[schema(example = "2026-12-07T21:30:00Z")]
    pub build_timestamp: &'static str,
    /// Short commit hash (`964bce7b`), suffixed `-dirty` when the tree had
    /// uncommitted changes; `unknown` when unstamped.
    #[schema(example = "964bce7b")]
    pub commit_hash: &'static str,
    /// kaniran-core crate version (`0.3.0`).
    #[schema(example = "0.3.0")]
    pub kaniran_core_version: &'static str,
}

impl BuildInfo {
    /// The stamps this binary was compiled with.
    #[must_use]
    pub fn current() -> Self {
        Self::from_stamps(
            option_env!("KANIRAN_BUILD_TIMESTAMP"),
            option_env!("KANIRAN_GIT_COMMIT"),
        )
    }

    /// Build info from raw compile-time stamps; unset or blank → `unknown`.
    fn from_stamps(
        build_timestamp: Option<&'static str>,
        commit_hash: Option<&'static str>,
    ) -> Self {
        Self {
            build_timestamp: stamp_or_unknown(build_timestamp),
            commit_hash: stamp_or_unknown(commit_hash),
            kaniran_core_version: KANIRAN_CORE_VERSION,
        }
    }
}

fn stamp_or_unknown(stamp: Option<&'static str>) -> &'static str {
    match stamp {
        Some(value) if !value.trim().is_empty() => value,
        _ => UNKNOWN_STAMP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamped_build_reports_its_stamps() {
        let info = BuildInfo::from_stamps(Some("2026-12-07T21:30:00Z"), Some("964bce7b"));
        assert_eq!(info.build_timestamp, "2026-12-07T21:30:00Z");
        assert_eq!(info.commit_hash, "964bce7b");
        assert_eq!(info.kaniran_core_version, KANIRAN_CORE_VERSION);
    }

    #[test]
    fn dirty_commit_suffix_passes_through() {
        let info = BuildInfo::from_stamps(Some("2026-12-07T21:30:00Z"), Some("964bce7b-dirty"));
        assert_eq!(info.commit_hash, "964bce7b-dirty");
    }

    #[test]
    fn unset_stamps_report_unknown() {
        let info = BuildInfo::from_stamps(None, None);
        assert_eq!(info.build_timestamp, UNKNOWN_STAMP);
        assert_eq!(info.commit_hash, UNKNOWN_STAMP);
    }

    #[test]
    fn blank_stamps_report_unknown() {
        // `--build-arg KANIRAN_GIT_COMMIT=` reaches the compiler as an empty variable.
        let info = BuildInfo::from_stamps(Some(""), Some("  "));
        assert_eq!(info.build_timestamp, UNKNOWN_STAMP);
        assert_eq!(info.commit_hash, UNKNOWN_STAMP);
    }

    #[test]
    fn one_stamp_set_leaves_the_other_unknown() {
        let info = BuildInfo::from_stamps(None, Some("964bce7b"));
        assert_eq!(info.build_timestamp, UNKNOWN_STAMP);
        assert_eq!(info.commit_hash, "964bce7b");
    }

    #[test]
    fn server_and_core_share_the_workspace_version() {
        // KANIRAN_CORE_VERSION is this crate's version; it equals kaniran-core's
        // only while both inherit the workspace version.
        for manifest in [
            include_str!("../Cargo.toml"),
            include_str!("../../kaniran-core/Cargo.toml"),
        ] {
            assert!(
                manifest
                    .lines()
                    .any(|line| line.trim() == "version.workspace = true"),
                "manifest no longer inherits the workspace version"
            );
        }
    }
}
