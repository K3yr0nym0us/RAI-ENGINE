//! Command-line configuration for the native launcher.

use crate::i18n::Locale;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub locale: Locale,
}

impl Default for Cli {
    fn default() -> Self {
        Self { locale: Locale::En }
    }
}

impl Cli {
    pub fn parse_from<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self::parse_from_with_default(args, Locale::En)
    }

    /// `--locale` overrides `default_locale`; the latter comes from persisted
    /// preferences when no locale is passed on the command line.
    pub fn parse_from_with_default<I, S>(args: I, default_locale: Locale) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut cli = Self {
            locale: default_locale,
        };
        let mut iter = args.into_iter().map(|arg| arg.as_ref().to_owned());
        while let Some(arg) = iter.next() {
            if let Some(value) = arg.strip_prefix("--locale=") {
                cli.locale = Locale::parse(value);
            } else if arg == "--locale"
                && let Some(value) = iter.next()
            {
                cli.locale = Locale::parse(&value);
            }
        }
        cli
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use crate::i18n::Locale;

    #[test]
    fn defaults_to_english() {
        assert_eq!(Cli::parse_from(["rer_engine_launcher"]), Cli::default());
    }

    #[test]
    fn uses_the_persisted_default_locale_until_the_flag_overrides_it() {
        assert_eq!(
            Cli::parse_from_with_default(["rer_engine_launcher"], Locale::Es).locale,
            Locale::Es
        );
        assert_eq!(
            Cli::parse_from_with_default(["rer_engine_launcher", "--locale", "en"], Locale::Es)
                .locale,
            Locale::En
        );
    }

    #[test]
    fn reads_separated_and_inline_locale() {
        assert_eq!(
            Cli::parse_from(["rer_engine_launcher", "--locale", "es"]).locale,
            Locale::Es
        );
        assert_eq!(
            Cli::parse_from(["rer_engine_launcher", "--locale=es"]).locale,
            Locale::Es
        );
    }

    #[test]
    fn ignores_unknown_values() {
        assert_eq!(
            Cli::parse_from(["rer_engine_launcher", "--unknown", "es"]).locale,
            Locale::En
        );
        assert_eq!(
            Cli::parse_from(["rer_engine_launcher", "--locale"]).locale,
            Locale::En
        );
    }
}
