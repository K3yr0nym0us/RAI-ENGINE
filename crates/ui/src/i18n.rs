//! Catálogos de la interfaz compartida por el launcher y el editor.
//!
//! Los textos viven en `assets/i18n/ui/<locale>.json` con el mismo contrato
//! [`Catalog`](rai_engine_core::i18n::Catalog) que usan los proyectos: la clave
//! es el texto fuente en inglés y cada idioma aporta su plantilla. La búsqueda
//! conserva el fallback por mensaje del núcleo y cae al inglés cuando falta una
//! traducción.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use rai_engine_core::i18n::{Catalog, CatalogSet, LocaleId, TextId};

const EN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/en.json"
));
const ES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/es.json"
));
const DE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/de.json"
));
const PT_BR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/pt-BR.json"
));
const ZH_HANS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/zh-Hans.json"
));
const JA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/i18n/ui/ja.json"
));

/// One language offered by the native windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocaleInfo {
    /// Normalized BCP-47 identifier, also used by `settings.json`.
    pub code: &'static str,
    /// Language name shown in the selector, written in that language.
    pub native_name: &'static str,
    /// Compact badge for the launcher toggle.
    pub badge: &'static str,
}

/// Languages embedded in the binaries, in selector order.
pub const SUPPORTED: [LocaleInfo; 6] = [
    LocaleInfo {
        code: "en",
        native_name: "English",
        badge: "EN",
    },
    LocaleInfo {
        code: "es",
        native_name: "Español",
        badge: "ES",
    },
    LocaleInfo {
        code: "de",
        native_name: "Deutsch",
        badge: "DE",
    },
    LocaleInfo {
        code: "pt-BR",
        native_name: "Português (BR)",
        badge: "PT",
    },
    LocaleInfo {
        code: "zh-Hans",
        native_name: "简体中文",
        badge: "中文",
    },
    LocaleInfo {
        code: "ja",
        native_name: "日本語",
        badge: "日本語",
    },
];

/// Active UI language, represented by its index in [`SUPPORTED`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Locale(usize);

impl Locale {
    /// Parses a locale and maps it to the closest embedded language.
    ///
    /// Invalid identifiers fall back to English. Region variants resolve to the
    /// language catalog (`de-AT` → `de`, `pt-PT` → `pt-BR`), while Traditional
    /// Chinese is not mapped to the Simplified catalog.
    pub fn parse(value: &str) -> Self {
        let Ok(id) = LocaleId::parse(value) else {
            return Self::default();
        };
        Self::from_locale_id(&id).unwrap_or_default()
    }

    /// Returns the normalized code used in preferences and engine IPC.
    pub const fn as_str(self) -> &'static str {
        SUPPORTED[self.0].code
    }

    /// Returns the language name written in that language.
    pub const fn native_name(self) -> &'static str {
        SUPPORTED[self.0].native_name
    }

    /// Returns the compact badge used by the launcher toggle.
    pub const fn badge(self) -> &'static str {
        SUPPORTED[self.0].badge
    }

    /// Advances to the next embedded language, wrapping around.
    pub const fn next(self) -> Self {
        Self((self.0 + 1) % SUPPORTED.len())
    }

    /// Parses a [`LocaleId`] into an embedded language.
    pub fn from_locale_id(id: &LocaleId) -> Option<Self> {
        resolve_index(id).map(Self)
    }

    /// Returns every embedded language in selector order.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..SUPPORTED.len()).map(Self)
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Returns whether an embedded catalog exists for `id` in the UI namespace.
#[must_use]
pub fn is_supported(id: &LocaleId) -> bool {
    resolve_index(id).is_some()
}

/// Resolves `key` in `locale`, falling back to the English source.
#[must_use]
pub fn t(locale: Locale, key: &'static str) -> &'static str {
    strings()
        .maps
        .get(locale.0)
        .and_then(|map| map.get(&(key, None)))
        .copied()
        .unwrap_or(key)
}

/// Resolves a contextual message for keys that share the same English source.
#[must_use]
pub fn t_ctx(locale: Locale, key: &'static str, context: &'static str) -> &'static str {
    strings()
        .maps
        .get(locale.0)
        .and_then(|map| map.get(&(key, Some(context))))
        .copied()
        .unwrap_or(key)
}

fn resolve_index(id: &LocaleId) -> Option<usize> {
    for (index, info) in SUPPORTED.iter().enumerate() {
        let candidate = LocaleId::parse(info.code).expect("embedded UI locales are valid");
        if candidate == *id {
            return Some(index);
        }
    }

    let language = id.language();
    if language == "zh" {
        if id.script() == Some("Hant") {
            return None;
        }
        return SUPPORTED.iter().position(|info| info.code == "zh-Hans");
    }

    for (index, info) in SUPPORTED.iter().enumerate() {
        let candidate = LocaleId::parse(info.code).expect("embedded UI locales are valid");
        if candidate.language() != language {
            continue;
        }
        if id.script().is_some() && candidate.script() != id.script() {
            continue;
        }
        return Some(index);
    }
    None
}

struct UiStrings {
    maps: Vec<HashMap<(&'static str, Option<&'static str>), &'static str>>,
}

fn strings() -> &'static UiStrings {
    static STRINGS: OnceLock<UiStrings> = OnceLock::new();
    STRINGS.get_or_init(build_strings)
}

fn build_strings() -> UiStrings {
    let sources = [EN, ES, DE, PT_BR, ZH_HANS, JA];
    let mut catalogs = Vec::with_capacity(SUPPORTED.len());
    let mut locales = Vec::with_capacity(SUPPORTED.len());

    for (info, source) in SUPPORTED.iter().zip(sources) {
        let catalog = Catalog::from_json_str(source).unwrap_or_else(|error| {
            panic!("invalid embedded UI catalog for {}: {error}", info.code)
        });
        let expected = LocaleId::parse(info.code).expect("embedded UI locales are valid");
        assert_eq!(
            catalog.locale, expected,
            "embedded UI catalog {} declares another locale",
            info.code
        );
        locales.push(expected);
        catalogs.push(catalog);
    }

    // La clave es el texto fuente en inglés; los catálogos contextuales se
    // resuelven aparte y no participan en la lista principal.
    let keys: Vec<TextId> = catalogs[0].entries.keys().cloned().collect();

    let set = CatalogSet::new(locales[0].clone(), locales[0].clone(), catalogs);
    let mut maps = Vec::with_capacity(locales.len());
    for locale in &locales {
        let mut map = HashMap::with_capacity(keys.len());
        for id in &keys {
            let key: &'static str = Box::leak(id.key.clone().into_boxed_str());
            let context: Option<&'static str> = id
                .context
                .as_ref()
                .map(|value| &*Box::leak(value.clone().into_boxed_str()));
            let translated = set
                .text(locale, id)
                .map(|value| &*Box::leak(value.to_owned().into_boxed_str()))
                .unwrap_or(key);
            map.insert((key, context), translated);
        }
        maps.push(map);
    }

    UiStrings { maps }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_region_variants_and_rejects_traditional_chinese() {
        assert_eq!(Locale::parse("de-AT"), Locale::parse("de"));
        assert_eq!(Locale::parse("pt-PT"), Locale::parse("pt-BR"));
        assert_eq!(Locale::parse("pt"), Locale::parse("pt-BR"));
        assert_eq!(Locale::parse("ja-JP"), Locale::parse("ja"));
        assert_eq!(Locale::parse("zh-CN"), Locale::parse("zh-Hans"));
        assert_eq!(Locale::parse("zh-Hant"), Locale::default());
        assert_eq!(Locale::parse("fr"), Locale::default());
        assert_eq!(Locale::parse("not-a-locale"), Locale::default());
    }

    #[test]
    fn resolves_english_spanish_and_new_languages() {
        assert_eq!(t(Locale::parse("en"), "Scenes"), "Scenes");
        assert_eq!(t(Locale::parse("es"), "Scenes"), "Escenas");
        assert_eq!(t(Locale::parse("fr"), "Scenes"), "Scenes");
        assert_eq!(t(Locale::parse("de"), "Scenes"), "Szenen");
        assert_eq!(t(Locale::parse("pt-BR"), "Scenes"), "Cenas");
        assert_eq!(t(Locale::parse("zh-Hans"), "Scenes"), "场景");
        assert_eq!(t(Locale::parse("ja"), "Scenes"), "シーン");
        assert_eq!(
            t(Locale::parse("es"), "Import variants"),
            "Importar variantes"
        );
    }

    #[test]
    fn resolves_contextual_messages() {
        assert_eq!(
            t_ctx(Locale::parse("es"), "Environment", "world"),
            "Entorno"
        );
        assert_eq!(t_ctx(Locale::parse("es"), "Remove", "emitter"), "Eliminar");
        assert_eq!(t_ctx(Locale::parse("es"), "Off", "taa"), "Off");
        assert_eq!(
            t_ctx(Locale::parse("en"), "Environment", "world"),
            "Environment"
        );
    }

    #[test]
    fn every_catalog_shares_the_english_key_set() {
        for locale in Locale::all().skip(1) {
            for key in catalogs_key_set() {
                assert!(
                    strings()
                        .maps
                        .get(locale.0)
                        .and_then(|map| map.get(&(key, None)))
                        .is_some(),
                    "missing key {key:?} in {}",
                    locale.as_str()
                );
            }
        }
    }

    fn catalogs_key_set() -> Vec<&'static str> {
        strings().maps[0].keys().map(|(key, _)| *key).collect()
    }

    #[test]
    fn no_catalog_has_orphan_keys_missing_from_english() {
        // Localized text accidentally used as id.key/source creates dead
        // entries the maps above never consult; every non-EN key must
        // exist in the EN catalog (EN keys missing elsewhere fall back).
        let en = Catalog::from_json_str(EN).expect("en catalog");
        let en_keys: std::collections::HashSet<&str> =
            en.entries.keys().map(|id| id.key.as_str()).collect();
        for (code, source) in [
            ("es", ES),
            ("de", DE),
            ("pt-BR", PT_BR),
            ("zh-Hans", ZH_HANS),
            ("ja", JA),
        ] {
            let catalog = Catalog::from_json_str(source).expect("catalog");
            for id in catalog.entries.keys() {
                assert!(
                    en_keys.contains(id.key.as_str()),
                    "orphan key {:?} in {} (missing from en)",
                    id.key,
                    code
                );
            }
        }
    }
}
