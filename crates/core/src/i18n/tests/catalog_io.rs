use serde_json::json;

use crate::i18n::{Catalog, CatalogSet, I18nConfig, MessageTemplate, PluralCategory};

use super::helpers::{
    TestCatalogDirectory, catalog_document, catalog_document_with_source, locale,
};

#[test]
fn catalog_json_helpers_round_trip_pretty_json_without_a_version() {
    let catalog = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "Hello {name}",
        json!({"text": "Hello {name}"}),
    ))
    .unwrap();

    let pretty = catalog.to_json_pretty().unwrap();
    assert!(pretty.contains("\n  \"locale\": \"en\""), "{pretty}");
    assert!(!pretty.contains("version"), "{pretty}");
    assert_eq!(Catalog::from_json_str(&pretty).unwrap(), catalog);
}

#[test]
fn catalog_loading_reads_paths_from_disk_in_declared_order() {
    let directory = TestCatalogDirectory::new("load");
    let english = directory.write("en.json", &catalog_document(json!({"text": "Hello"})));
    let spanish_json = catalog_document_with_source("es", "Hello", json!({"text": "Hola"}));
    let spanish = directory.write("es.json", &spanish_json);

    let loaded = CatalogSet::load(&[spanish.clone(), english.clone()]).unwrap();
    assert_eq!(loaded.default_language, locale("en"));
    assert_eq!(loaded.fallback_language, locale("en"));
    assert_eq!(
        loaded
            .catalogs
            .iter()
            .map(|catalog| catalog.locale.clone())
            .collect::<Vec<_>>(),
        vec![locale("es"), locale("en")]
    );

    let config = I18nConfig {
        default_language: locale("es"),
        fallback_language: locale("en"),
        catalog_paths: vec![english, spanish],
    };
    let configured = config.load_catalogs().unwrap();
    assert_eq!(configured.default_language, locale("es"));
    assert_eq!(configured.fallback_language, locale("en"));
    assert_eq!(
        configured
            .catalogs
            .iter()
            .map(|catalog| catalog.locale.clone())
            .collect::<Vec<_>>(),
        vec![locale("en"), locale("es")]
    );
}

#[test]
fn catalog_loading_reports_path_and_json_errors() {
    let directory = TestCatalogDirectory::new("errors");
    let missing = directory.path.join("missing.json");
    let error = CatalogSet::load(&[missing]).unwrap_err();
    assert!(error.contains("failed to read catalog"), "{error}");
    assert!(error.contains("missing.json"), "{error}");

    let invalid = directory.write("invalid.json", "{");
    let config = I18nConfig {
        catalog_paths: vec![invalid],
        ..I18nConfig::default()
    };
    let error = config.load_catalogs().unwrap_err();
    assert!(error.contains("failed to parse catalog"), "{error}");
    assert!(error.contains("invalid.json"), "{error}");
}

#[test]
fn catalog_loading_rejects_invalid_placeholders() {
    let directory = TestCatalogDirectory::new("invalid-placeholder");
    let path = directory.write(
        "invalid-placeholder.json",
        &catalog_document(json!({"text": "Hello {bad-name}"})),
    );

    let error = CatalogSet::load(&[path]).unwrap_err();
    assert!(error.contains("invalid placeholder"), "{error}");
    assert!(error.contains("bad-name"), "{error}");
}

#[test]
fn catalog_loading_rejects_empty_templates_and_plural_forms_without_other() {
    for (template, expected) in [
        (json!({}), "must define either text or plural forms"),
        (json!({"text": "   "}), "template text must not be empty"),
        (json!({"pluralForms": {}}), "plural forms must not be empty"),
        (
            json!({"pluralForms": {"one": "{count} item"}}),
            "must include the 'other' category",
        ),
        (
            json!({"pluralForms": {"other": ""}}),
            "template text must not be empty",
        ),
        (
            json!({"text": "Hello", "pluralForms": {"other": "Hello"}}),
            "must not define both text and plural forms",
        ),
    ] {
        let error = Catalog::from_json_str(&catalog_document(template))
            .expect_err("invalid template must be rejected")
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn catalog_validation_rejects_missing_placeholders() {
    let error = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "Hello {name}",
        json!({"text": "Hola"}),
    ))
    .expect_err("missing placeholders must be rejected")
    .to_string();

    assert!(error.contains("placeholder mismatch in text"), "{error}");
    assert!(error.contains("missing placeholders"), "{error}");
    assert!(error.contains("\"name\""), "{error}");
}

#[test]
fn catalog_validation_rejects_extra_placeholders() {
    let error = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "Hello",
        json!({"text": "Hola {name}"}),
    ))
    .expect_err("extra placeholders must be rejected")
    .to_string();

    assert!(error.contains("placeholder mismatch in text"), "{error}");
    assert!(error.contains("extra placeholders"), "{error}");
    assert!(error.contains("\"name\""), "{error}");
}

#[test]
fn catalog_validation_allows_reordered_placeholders() {
    let catalog = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "Hello {name}, {count}",
        json!({"text": "{count}: Hola {name}"}),
    ))
    .expect("reordering the same placeholders should be accepted");

    assert_eq!(
        catalog.entries.values().next().unwrap().template,
        MessageTemplate::text("{count}: Hola {name}")
    );
}

#[test]
fn catalog_validation_compares_placeholders_in_every_plural_form() {
    let error = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "{count} item",
        json!({
            "pluralForms": {
                "one": "{count} item",
                "other": "{name} items"
            }
        }),
    ))
    .expect_err("each plural form must preserve the source placeholders")
    .to_string();

    assert!(
        error.contains("placeholder mismatch in other plural form"),
        "{error}"
    );
    assert!(error.contains("missing placeholders"), "{error}");
    assert!(error.contains("\"count\""), "{error}");
    assert!(error.contains("extra placeholders"), "{error}");
    assert!(error.contains("\"name\""), "{error}");

    let catalog = Catalog::from_json_str(&catalog_document_with_source(
        "en",
        "{count} item",
        json!({
            "pluralForms": {
                "one": "item {count}",
                "other": "{count} items"
            }
        }),
    ))
    .expect("plural forms may reorder the source placeholders");
    assert_eq!(
        catalog
            .entries
            .values()
            .next()
            .unwrap()
            .template
            .plural_forms
            .as_ref()
            .unwrap()[&PluralCategory::One],
        "item {count}"
    );
}
