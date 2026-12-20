use crate::i18n::{FormatError, PseudolocalizationConfig, pseudolocalize_template};

#[test]
fn pseudolocalization_preserves_placeholders_verbatim() {
    let config = PseudolocalizationConfig {
        expansion_ratio: 1.0,
        prefix: "<".to_owned(),
        suffix: ">".to_owned(),
        replace_accents: false,
        fake_bidi: false,
    };
    let template = "{name} has {item_count} and {name}";

    let pseudolocalized = pseudolocalize_template(template, &config).unwrap();
    assert_eq!(pseudolocalized, format!("<{template}>"));
    assert_eq!(
        config.pseudolocalize_template(template).unwrap(),
        pseudolocalized
    );
}

#[test]
fn pseudolocalization_expands_literal_text_without_changing_placeholders() {
    let config = PseudolocalizationConfig {
        expansion_ratio: 2.0,
        prefix: String::new(),
        suffix: String::new(),
        replace_accents: false,
        fake_bidi: false,
    };

    let pseudolocalized = pseudolocalize_template("Hi{name}", &config).unwrap();
    assert_eq!(pseudolocalized, "Hi{name}~~");
    assert_eq!(pseudolocalized.matches("{name}").count(), 1);
}

#[test]
fn pseudolocalization_caps_expansion_ratio_and_additional_characters() {
    let config = PseudolocalizationConfig {
        expansion_ratio: f32::MAX,
        prefix: String::new(),
        suffix: String::new(),
        replace_accents: false,
        fake_bidi: false,
    };

    let ten_times_source = "x".repeat(100);
    let ten_times_expanded = pseudolocalize_template(&ten_times_source, &config).unwrap();
    assert_eq!(ten_times_expanded.chars().count(), 1_000);
    assert_eq!(ten_times_expanded.matches('~').count(), 900);

    let additional_cap_source = "x".repeat(1_000);
    let additional_cap_expanded = pseudolocalize_template(&additional_cap_source, &config).unwrap();
    assert_eq!(additional_cap_expanded.chars().count(), 1_000 + 4_096);
    assert_eq!(additional_cap_expanded.matches('~').count(), 4_096);
}

#[test]
fn pseudolocalization_optionally_adds_accents_and_rtl_marks() {
    let config = PseudolocalizationConfig {
        expansion_ratio: 1.0,
        prefix: "[".to_owned(),
        suffix: "]".to_owned(),
        replace_accents: true,
        fake_bidi: true,
    };

    assert_eq!(
        pseudolocalize_template("Hola {name}", &config).unwrap(),
        "\u{200f}[Hólá {name}]\u{200f}"
    );
}

#[test]
fn pseudolocalization_rejects_invalid_placeholders() {
    let config = PseudolocalizationConfig::default();
    assert!(matches!(
        pseudolocalize_template("Hello {", &config),
        Err(FormatError::UnclosedPlaceholder { position: 6 })
    ));
}
