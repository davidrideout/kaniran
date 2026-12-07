//! Rust-only sidecar: reads the `match_ichiran` setting.
//!
//! `match_ichiran = true` in `kaniran.toml`, or `MATCH_ICHIRAN=true` in the
//! environment (env overrides the file), turns off every deliberate
//! segmentation difference from ichiran, so the output is ichiran's. Unset
//! means `false`: the differences are on. Accepted values are those of
//! [`config::Config::get_bool`]: true / false, 1 / 0, yes / no, on / off.

use crate::conn::kani_context::Error;
use config::{Config, ConfigError, Environment, File};

/// The config key, also the lowercased env var name `MATCH_ICHIRAN`.
pub const KANI_MATCH_ICHIRAN_KEY: &str = "match_ichiran";

/// `match_ichiran` from `kaniran.toml` in the current directory and the
/// environment; `false` when neither sets it.
pub fn get_kani_match_ichiran_env() -> Result<bool, Error> {
    let cfg = Config::builder()
        .add_source(File::with_name("kaniran").required(false))
        .add_source(Environment::default())
        .build()?;
    match_ichiran_from_config(&cfg)
}

/// Missing key → `false`; a value that is not a boolean → [`Error::Config`].
fn match_ichiran_from_config(cfg: &Config) -> Result<bool, Error> {
    match cfg.get_bool(KANI_MATCH_ICHIRAN_KEY) {
        Ok(value) => Ok(value),
        Err(ConfigError::NotFound(_)) => Ok(false),
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(value: Option<&str>) -> Config {
        let builder = Config::builder();
        let builder = match value {
            Some(text) => builder.set_override(KANI_MATCH_ICHIRAN_KEY, text).unwrap(),
            None => builder,
        };
        builder.build().unwrap()
    }

    #[test]
    fn unset_means_the_differences_are_on() {
        assert!(!match_ichiran_from_config(&config_with(None)).unwrap());
    }

    #[test]
    fn boolean_spellings_are_read() {
        for (text, expected) in [
            ("true", true),
            ("1", true),
            ("yes", true),
            ("on", true),
            ("false", false),
            ("0", false),
            ("no", false),
            ("off", false),
        ] {
            assert_eq!(
                match_ichiran_from_config(&config_with(Some(text))).unwrap(),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn a_value_that_is_not_a_boolean_is_an_error() {
        let result = match_ichiran_from_config(&config_with(Some("ichiran")));
        assert!(matches!(result, Err(Error::Config(_))), "{result:?}");
    }

    #[test]
    fn env_var_is_read_under_its_lowercased_name() {
        let cfg = Config::builder()
            .add_source(
                Environment::default().source(Some(
                    [("MATCH_ICHIRAN".to_string(), "true".to_string())].into_iter().collect(),
                )),
            )
            .build()
            .unwrap();
        assert!(match_ichiran_from_config(&cfg).unwrap());
    }
}
