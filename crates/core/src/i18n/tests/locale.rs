use crate::i18n::LocaleId;

use super::helpers::locale;

#[test]
fn locale_normalizes_bcp47_and_underscores() {
    let value = locale("  ZH_hAnS_cn  ");
    assert_eq!(value.to_string(), "zh-Hans-CN");
    assert_eq!(value.language(), "zh");
    assert_eq!(value.script(), Some("Hans"));
    assert_eq!(value.region(), Some("CN"));
    assert!(value.variants().is_empty());

    let variant = locale("DE_1901");
    assert_eq!(variant.to_string(), "de-1901");
    assert_eq!(variant.variants(), vec!["1901"]);
}

#[test]
fn locale_rejects_empty_and_malformed_identifiers() {
    for invalid in ["", "   ", "en--US", "123", "en US"] {
        assert!(LocaleId::parse(invalid).is_err(), "accepted {invalid:?}");
    }
}

#[test]
fn locale_fallback_candidates_preserve_script_and_drop_variants_in_order() {
    assert_eq!(
        locale("zh-Hans-CN")
            .fallback_candidates()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec!["zh-Hans-CN", "zh-Hans", "zh"]
    );
    assert_eq!(
        locale("de-1901")
            .fallback_candidates()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec!["de-1901", "de"]
    );
    assert_eq!(
        locale("en-US-u-ca-gregory")
            .fallback_candidates()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec!["en-US-u-ca-gregory", "en-US", "en"]
    );
}

#[test]
fn locale_serde_is_a_normalized_string() {
    let serialized = serde_json::to_string(&locale("ES_MX")).unwrap();
    assert_eq!(serialized, "\"es-MX\"");
    assert_eq!(
        serde_json::from_str::<LocaleId>("\"pt_BR\"").unwrap(),
        locale("pt-BR")
    );
    assert!(serde_json::from_str::<LocaleId>("\"en--US\"").is_err());
}
