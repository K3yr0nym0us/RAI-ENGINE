use serde_json::json;

use crate::i18n::{Catalog, CatalogSet, LocalizedText, MessageTemplate, TextId, TextValue};

use super::helpers::{arguments, entry, locale, localized};

#[test]
fn most_specific_requested_locale_wins_over_catalog_order() {
    let mut base = Catalog::new(locale("es"), "ui");
    base.insert("hello", entry("Hello", MessageTemplate::text("Hola base")));
    let mut regional = Catalog::new(locale("es-MX"), "ui");
    regional.insert("hello", entry("Hello", MessageTemplate::text("Hola MX")));

    let set = CatalogSet::new(locale("en"), locale("en"), vec![base, regional]);
    let resolved = set
        .resolve(&locale("es-MX"), &localized("ui", "hello", "Hello"))
        .unwrap();
    assert_eq!(resolved.display, "Hola MX");
    assert_eq!(resolved.locale, locale("es-MX"));
    assert!(!resolved.stale);
}

#[test]
fn zh_hans_cn_falls_back_to_zh_hans_before_language_only() {
    let mut language = Catalog::new(locale("zh"), "ui");
    language.insert("hello", entry("Hello", MessageTemplate::text("语言")));
    let mut script = Catalog::new(locale("zh-Hans"), "ui");
    script.insert("hello", entry("Hello", MessageTemplate::text("简体")));

    let set = CatalogSet::new(locale("en"), locale("en"), vec![language, script]);
    let resolved = set
        .resolve(&locale("zh-Hans-CN"), &localized("ui", "hello", "Hello"))
        .unwrap();
    assert_eq!(resolved.display, "简体");
    assert_eq!(resolved.locale, locale("zh-Hans"));
}

#[test]
fn fallback_is_per_message_not_per_catalog() {
    let mut regional = Catalog::new(locale("es-MX"), "ui");
    regional.insert("first", entry("First", MessageTemplate::text("Primero")));
    let mut base = Catalog::new(locale("es"), "ui");
    base.insert("second", entry("Second", MessageTemplate::text("Segundo")));

    let set = CatalogSet::new(locale("en"), locale("en"), vec![regional, base]);
    assert_eq!(
        set.resolve(&locale("es-MX"), &localized("ui", "first", "First"))
            .unwrap()
            .display,
        "Primero"
    );
    assert_eq!(
        set.resolve(&locale("es-MX"), &localized("ui", "second", "Second"))
            .unwrap()
            .display,
        "Segundo"
    );
}

#[test]
fn configured_fallback_is_used_per_message_before_source() {
    let mut fallback = Catalog::new(locale("en"), "ui");
    fallback.insert("hello", entry("Hello", MessageTemplate::text("Hello")));
    let set = CatalogSet::new(locale("es"), locale("en-US"), vec![fallback]);

    let resolved = set
        .resolve(&locale("fr-CA"), &localized("ui", "hello", "Hello"))
        .unwrap();
    assert_eq!(resolved.display, "Hello");
    assert_eq!(resolved.locale, locale("en"));
    assert!(!resolved.stale);

    let missing = set
        .resolve(
            &locale("fr-CA"),
            &localized("ui", "missing", "Source fallback"),
        )
        .unwrap();
    assert_eq!(missing.display, "Source fallback");
    assert_eq!(missing.locale, locale("en-US"));
    assert!(missing.stale);
}

#[test]
fn missing_key_returns_formatted_source_never_the_key() {
    let set = CatalogSet::new(locale("en"), locale("es"), vec![]);
    let text = localized("ui", "internal.missing.key", "Hello {name}")
        .with_arguments(arguments(&[("name", json!("Ada"))]));
    let resolved = set.resolve(&locale("fr"), &text).unwrap();
    assert_eq!(resolved.display, "Hello Ada");
    assert_eq!(resolved.source, "Hello {name}");
    assert!(resolved.stale);
    assert!(!resolved.display.contains("internal.missing.key"));
}

#[test]
fn namespaces_are_isolated() {
    let mut ui = Catalog::new(locale("en"), "ui");
    ui.insert("same", entry("Same", MessageTemplate::text("UI text")));
    let mut gameplay = Catalog::new(locale("en"), "gameplay");
    gameplay.insert(
        "same",
        entry("Same", MessageTemplate::text("Gameplay text")),
    );
    let set = CatalogSet::new(locale("en"), locale("en"), vec![ui, gameplay]);

    assert_eq!(
        set.resolve(&locale("en"), &localized("ui", "same", "Same"))
            .unwrap()
            .display,
        "UI text"
    );
    assert_eq!(
        set.resolve(&locale("en"), &localized("gameplay", "same", "Same"))
            .unwrap()
            .display,
        "Gameplay text"
    );
    assert_eq!(
        set.resolve(&locale("en"), &localized("other", "same", "Source"))
            .unwrap()
            .display,
        "Source"
    );
}

#[test]
fn catalog_context_lookup_uses_exact_key_and_context() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert("open", entry("Open", MessageTemplate::text("Open")));
    catalog.insert_with_context(
        "open",
        "menu",
        entry("Open", MessageTemplate::text("Open menu")),
    );
    let set = CatalogSet::new(locale("en"), locale("en"), vec![catalog]);

    assert_eq!(
        set.resolve(
            &locale("en"),
            &LocalizedText::new(TextId::new("ui", "open").with_context("menu"), "Open")
        )
        .unwrap()
        .display,
        "Open menu"
    );
    assert_eq!(
        set.resolve(
            &locale("en"),
            &LocalizedText::new(
                TextId::new("ui", "open").with_context("toolbar"),
                "Open source",
            )
        )
        .unwrap()
        .display,
        "Open source"
    );
}

#[test]
fn equal_locale_catalogs_follow_declared_precedence() {
    let mut first = Catalog::new(locale("en"), "ui");
    first.insert("hello", entry("Hello", MessageTemplate::text("First")));
    let mut second = Catalog::new(locale("en"), "ui");
    second.insert("hello", entry("Hello", MessageTemplate::text("Second")));
    let set = CatalogSet::new(locale("en"), locale("en"), vec![first, second]);

    assert_eq!(
        set.resolve(&locale("en"), &localized("ui", "hello", "Hello"))
            .unwrap()
            .display,
        "First"
    );
}

#[test]
fn exact_variant_match_wins_and_variant_falls_back_to_language() {
    let mut base = Catalog::new(locale("de"), "ui");
    base.insert("hello", entry("Hello", MessageTemplate::text("Hallo")));
    let mut variant = Catalog::new(locale("de-1901"), "ui");
    variant.insert(
        "hello",
        entry("Hello", MessageTemplate::text("Hallo (1901)")),
    );
    let set = CatalogSet::new(locale("en"), locale("en"), vec![base, variant]);

    assert_eq!(
        set.resolve(&locale("de-1901"), &localized("ui", "hello", "Hello"))
            .unwrap()
            .display,
        "Hallo (1901)"
    );
    assert_eq!(
        set.resolve(&locale("de-CH"), &localized("ui", "hello", "Hello"))
            .unwrap()
            .display,
        "Hallo"
    );
}

#[test]
fn lookup_and_formatting_are_separate() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert(
        "hello",
        entry("Hello {name}", MessageTemplate::text("Hello {name}")),
    );
    let set = CatalogSet::new(locale("en"), locale("en"), vec![catalog]);
    let lookup = set.lookup(&locale("en"), &localized("ui", "hello", "Hello {name}"));

    assert_eq!(
        CatalogSet::format_lookup(&lookup, Some(&arguments(&[("name", json!("Ada"))]))).unwrap(),
        "Hello Ada"
    );
    assert_eq!(
        CatalogSet::format_lookup(&lookup, Some(&arguments(&[("name", json!("Lin"))]))).unwrap(),
        "Hello Lin"
    );
}

#[test]
fn stale_tracks_missing_or_changed_catalog_source() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert("fresh", entry("Fresh", MessageTemplate::text("Fresco")));
    catalog.insert(
        "stale",
        entry("Old source", MessageTemplate::text("Traducción vieja")),
    );
    let set = CatalogSet::new(locale("en"), locale("en"), vec![catalog]);

    assert!(
        !set.resolve(&locale("en"), &localized("ui", "fresh", "Fresh"))
            .unwrap()
            .stale
    );
    assert!(
        set.resolve(&locale("en"), &localized("ui", "stale", "New source"))
            .unwrap()
            .stale
    );
    assert!(
        set.resolve(&locale("en"), &localized("ui", "missing", "Missing"))
            .unwrap()
            .stale
    );
}

#[test]
fn default_language_and_literal_values_are_supported() {
    let mut catalog = Catalog::new(locale("es"), "ui");
    catalog.insert("hello", entry("Hello", MessageTemplate::text("Hola")));
    let set = CatalogSet::new(locale("es-MX"), locale("en"), vec![catalog]);

    let resolved = set
        .resolve_default(&localized("ui", "hello", "Hello"))
        .unwrap();
    assert_eq!(resolved.display, "Hola");
    assert_eq!(resolved.locale, locale("es"));

    let literal = set
        .resolve_value(&locale("fr"), &TextValue::literal("Literal"))
        .unwrap();
    assert_eq!(literal.display, "Literal");
    assert_eq!(literal.locale, locale("fr"));
    assert!(!literal.stale);
}

#[test]
fn catalog_lookup_distinguishes_keys_and_contexts() {
    let mut catalog = Catalog::new(locale("en"), "ui");
    catalog.insert("a:b", entry("first", MessageTemplate::text("first")));
    catalog.insert_with_context("a", "b", entry("second", MessageTemplate::text("second")));
    assert_eq!(
        catalog.get(&TextId::new("ui", "a:b")).unwrap().source,
        "first"
    );
    assert_eq!(
        catalog
            .get(&TextId::new("ui", "a").with_context("b"))
            .unwrap()
            .source,
        "second"
    );
    assert!(catalog.get(&TextId::new("other", "a:b")).is_none());
}

#[test]
fn resolved_text_serde_uses_camel_case() {
    let set = CatalogSet::new(locale("en"), locale("en"), vec![]);
    let resolved = set
        .resolve(&locale("en"), &localized("ui", "hello", "Hello"))
        .unwrap();
    let value = serde_json::to_value(resolved).unwrap();
    assert_eq!(
        value,
        json!({
            "display": "Hello",
            "locale": "en",
            "source": "Hello",
            "stale": true
        })
    );
}
