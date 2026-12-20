use serde_json::json;

use crate::i18n::{
    Catalog, CatalogSet, LocalizedText, MessageTemplate, PluralCategory, TextId, TextValue,
};

use super::helpers::{arguments, entry, locale, localized, plural};

#[test]
fn text_id_and_localized_text_use_camel_case_and_omit_none() {
    let id = TextId::new("player_ui", "save").with_context("toolbar");
    assert_eq!(
        serde_json::to_value(&id).unwrap(),
        json!({"namespace": "player_ui", "key": "save", "context": "toolbar"})
    );
    assert_eq!(
        serde_json::to_value(TextId::new("player_ui", "save")).unwrap(),
        json!({"namespace": "player_ui", "key": "save"})
    );

    let text = LocalizedText::new(id, "Save").with_arguments(arguments(&[("count", json!(2))]));
    assert_eq!(
        serde_json::to_value(text).unwrap(),
        json!({
            "id": {"namespace": "player_ui", "key": "save", "context": "toolbar"},
            "source": "Save",
            "arguments": {"count": 2}
        })
    );
}

#[test]
fn text_value_is_internally_tagged_with_camel_case_kind() {
    let localized_value = TextValue::Localized(localized("ui", "hello", "Hello"));
    assert_eq!(
        serde_json::to_value(localized_value).unwrap(),
        json!({
            "kind": "localized",
            "id": {"namespace": "ui", "key": "hello"},
            "source": "Hello"
        })
    );

    let literal = TextValue::Literal {
        value: "Untranslated".to_owned(),
    };
    assert_eq!(
        serde_json::to_value(literal.clone()).unwrap(),
        json!({"kind": "literal", "value": "Untranslated"})
    );
    assert_eq!(
        serde_json::from_value::<TextValue>(serde_json::to_value(literal).unwrap()).unwrap(),
        TextValue::literal("Untranslated")
    );
}

#[test]
fn catalog_and_config_serde_have_no_version_fields() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert("hello", entry("Hello", MessageTemplate::text("Hello")));
    let set = CatalogSet::new(locale("en"), locale("es"), vec![catalog]);
    let serialized = serde_json::to_string(&set).unwrap();
    assert!(!serialized.contains("version"));
    assert!(!serialized.contains("schemaVersion"));
    assert_eq!(
        serde_json::from_str::<CatalogSet>(&serialized).unwrap(),
        set
    );

    let config = crate::i18n::I18nConfig {
        default_language: locale("en"),
        fallback_language: locale("es"),
        catalog_paths: vec!["catalogs/en.json".into()],
    };
    let value = serde_json::to_value(config).unwrap();
    assert_eq!(value["defaultLanguage"], "en");
    assert_eq!(value["fallbackLanguage"], "es");
    assert_eq!(value["catalogPaths"], json!(["catalogs/en.json"]));
    assert!(value.get("version").is_none());
}

#[test]
fn catalog_json_uses_explicit_readable_entries_and_round_trips() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert("open", entry("Open", MessageTemplate::text("Open")));
    catalog.insert_with_context(
        "open",
        "menu",
        entry("Open", MessageTemplate::text("Open menu")),
    );

    let value = serde_json::to_value(&catalog).unwrap();
    assert_eq!(
        value,
        json!({
            "locale": "en",
            "namespace": "ui",
            "entries": [
                {
                    "id": {"namespace": "ui", "key": "open"},
                    "source": "Open",
                    "template": {"text": "Open"}
                },
                {
                    "id": {"namespace": "ui", "key": "open", "context": "menu"},
                    "source": "Open",
                    "template": {"text": "Open menu"}
                }
            ]
        })
    );

    let restored: Catalog = serde_json::from_value(value).unwrap();
    assert_eq!(restored, catalog);
    assert_eq!(restored.entries.len(), 2);
    assert_eq!(
        restored
            .get(&TextId::new("ui", "open").with_context("menu"))
            .unwrap()
            .template,
        MessageTemplate::text("Open menu")
    );
}

#[test]
fn catalog_deserialization_rejects_ambiguous_duplicate_ids() {
    let value = json!({
        "locale": "en",
        "namespace": "ui",
        "entries": [
            {
                "id": {"namespace": "ui", "key": "open", "context": "menu"},
                "source": "Open",
                "template": {"text": "Open menu"}
            },
            {
                "id": {"namespace": "ui", "key": "open", "context": "menu"},
                "source": "Changed source",
                "template": {"text": "Different translation"}
            }
        ]
    });

    let error = serde_json::from_value::<Catalog>(value)
        .expect_err("duplicate ids must be rejected")
        .to_string();
    assert!(error.contains("duplicate catalog entry"), "{error}");
}

#[test]
fn catalog_deserialization_rejects_entries_from_another_namespace() {
    let value = json!({
        "locale": "en",
        "namespace": "ui",
        "entries": [
            {
                "id": {"namespace": "gameplay", "key": "open"},
                "source": "Open",
                "template": {"text": "Open"}
            }
        ]
    });

    let error = serde_json::from_value::<Catalog>(value)
        .expect_err("mismatched namespaces must be rejected")
        .to_string();
    assert!(error.contains("does not belong to namespace"), "{error}");
}

#[test]
fn catalog_and_config_reject_unknown_fields() {
    let catalog_with_version = json!({
        "locale": "en",
        "namespace": "ui",
        "entries": [],
        "version": 1
    });
    let error = serde_json::from_value::<Catalog>(catalog_with_version)
        .expect_err("unknown catalog fields must be rejected")
        .to_string();
    assert!(error.contains("unknown field `version`"), "{error}");

    let catalog_with_entry_typo = json!({
        "locale": "en",
        "namespace": "ui",
        "entries": [
            {
                "id": {"namespace": "ui", "key": "open"},
                "source": "Open",
                "template": {"text": "Open"},
                "translation": "Open"
            }
        ]
    });
    let error = serde_json::from_value::<Catalog>(catalog_with_entry_typo)
        .expect_err("unknown entry fields must be rejected")
        .to_string();
    assert!(error.contains("unknown field `translation`"), "{error}");

    let config_with_typo = json!({
        "defaultLanguage": "en",
        "fallbackLanguage": "es",
        "catalogPaths": [],
        "fallbackLangauge": "es"
    });
    let error = serde_json::from_value::<crate::i18n::I18nConfig>(config_with_typo)
        .expect_err("unknown config fields must be rejected")
        .to_string();
    assert!(
        error.contains("unknown field `fallbackLangauge`"),
        "{error}"
    );

    let set_with_schema = json!({
        "defaultLanguage": "en",
        "fallbackLanguage": "es",
        "catalogs": [],
        "schemaVersion": 1
    });
    let error = serde_json::from_value::<CatalogSet>(set_with_schema)
        .expect_err("unknown catalog-set fields must be rejected")
        .to_string();
    assert!(error.contains("unknown field `schemaVersion`"), "{error}");
}

#[test]
fn message_template_plural_categories_serde_as_lowercase_keys() {
    let template = plural(&[
        (PluralCategory::One, "{count} item"),
        (PluralCategory::Other, "{count} items"),
    ]);
    let value = serde_json::to_value(template.clone()).unwrap();
    assert_eq!(
        value,
        json!({"pluralForms": {"one": "{count} item", "other": "{count} items"}})
    );
    assert_eq!(
        serde_json::from_value::<MessageTemplate>(value).unwrap(),
        template
    );
}
