use serde_json::json;

use crate::i18n::{FormatError, MessageTemplate, PluralCategory};

use super::helpers::{arguments, locale, plural};

#[test]
fn russian_cardinal_plurals_use_icu_categories() {
    let template = plural(&[
        (PluralCategory::One, "{count} файл"),
        (PluralCategory::Few, "{count} файла"),
        (PluralCategory::Many, "{count} файлов"),
        (PluralCategory::Other, "{count} файла"),
    ]);
    for (count, expected) in [
        (json!(1), "1 файл"),
        (json!(2), "2 файла"),
        (json!(5), "5 файлов"),
        (json!(21), "21 файл"),
        (json!(1.5), "1.5 файла"),
    ] {
        let resolved = crate::i18n::formatting::format_template(
            &template,
            &locale("ru"),
            &arguments(&[("count", count)]),
        )
        .unwrap();
        assert_eq!(resolved, expected);
    }
}

#[test]
fn arabic_cardinal_plurals_cover_zero_one_two_few_many_and_other() {
    let template = plural(&[
        (PluralCategory::Zero, "zero {count}"),
        (PluralCategory::One, "one {count}"),
        (PluralCategory::Two, "two {count}"),
        (PluralCategory::Few, "few {count}"),
        (PluralCategory::Many, "many {count}"),
        (PluralCategory::Other, "other {count}"),
    ]);
    for (count, expected) in [
        (json!(0), "zero 0"),
        (json!(1), "one 1"),
        (json!(2), "two 2"),
        (json!(3), "few 3"),
        (json!(11), "many 11"),
        (json!(100), "other 100"),
    ] {
        assert_eq!(
            crate::i18n::formatting::format_template(
                &template,
                &locale("ar"),
                &arguments(&[("count", count)]),
            )
            .unwrap(),
            expected
        );
    }
}

#[test]
fn decimal_visible_fraction_digits_participate_in_plural_selection() {
    let template = plural(&[
        (PluralCategory::One, "one {count}"),
        (PluralCategory::Other, "other {count}"),
    ]);
    assert_eq!(
        crate::i18n::formatting::format_template(
            &template,
            &locale("en"),
            &arguments(&[("count", json!(1))]),
        )
        .unwrap(),
        "one 1"
    );
    assert_eq!(
        crate::i18n::formatting::format_template(
            &template,
            &locale("en"),
            &arguments(&[("count", json!(1.0))]),
        )
        .unwrap(),
        "other 1.0"
    );
}

#[test]
fn named_placeholders_can_be_reordered_and_repeated() {
    let template = MessageTemplate::text("{actor} sent {item} to {recipient}; {actor} again");
    let rendered = crate::i18n::formatting::format_template(
        &template,
        &locale("en"),
        &arguments(&[
            ("actor", json!("Ada")),
            ("item", json!(3)),
            ("recipient", json!("Lin")),
        ]),
    )
    .unwrap();
    assert_eq!(rendered, "Ada sent 3 to Lin; Ada again");
}

#[test]
fn missing_placeholder_argument_has_a_clear_error() {
    let error = crate::i18n::formatting::format_template(
        &MessageTemplate::text("Hello {name}"),
        &locale("en"),
        &arguments(&[]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        FormatError::MissingArgument {
            name: "name".to_owned()
        }
    );
    assert!(error.to_string().contains("{name}"));
}

#[test]
fn invalid_placeholders_are_rejected_with_positions() {
    for template in ["{}", "{0}", "{bad-name}", "{with space}"] {
        assert!(
            matches!(
                crate::i18n::formatting::format_template(
                    &MessageTemplate::text(template),
                    &locale("en"),
                    &arguments(&[]),
                ),
                Err(FormatError::InvalidPlaceholder { .. })
            ),
            "accepted {template:?}"
        );
    }
    assert!(matches!(
        crate::i18n::formatting::format_template(
            &MessageTemplate::text("before {name"),
            &locale("en"),
            &arguments(&[]),
        ),
        Err(FormatError::UnclosedPlaceholder { position: 7 })
    ));
    assert!(matches!(
        crate::i18n::formatting::format_template(
            &MessageTemplate::text("before }"),
            &locale("en"),
            &arguments(&[]),
        ),
        Err(FormatError::UnexpectedClosingBrace { position: 7 })
    ));
    assert!(matches!(
        crate::i18n::formatting::format_template(
            &MessageTemplate::text("{{name}}"),
            &locale("en"),
            &arguments(&[]),
        ),
        Err(FormatError::InvalidPlaceholder { .. })
    ));
}

#[test]
fn plural_templates_report_missing_invalid_and_unavailable_forms() {
    assert_eq!(
        crate::i18n::formatting::format_template(
            &plural(&[(PluralCategory::Other, "other")]),
            &locale("en"),
            &arguments(&[]),
        ),
        Err(FormatError::MissingPluralArgument)
    );
    assert!(matches!(
        crate::i18n::formatting::format_template(
            &plural(&[(PluralCategory::Other, "other")]),
            &locale("en"),
            &arguments(&[("count", json!(true))]),
        ),
        Err(FormatError::InvalidPluralNumber { .. })
    ));
    assert!(matches!(
        crate::i18n::formatting::format_template(
            &plural(&[(PluralCategory::One, "one")]),
            &locale("en"),
            &arguments(&[("count", json!(2))]),
        ),
        Err(FormatError::MissingPluralForm { .. })
    ));
    assert_eq!(
        crate::i18n::formatting::format_template(
            &MessageTemplate {
                text: None,
                plural_forms: None
            },
            &locale("en"),
            &arguments(&[]),
        ),
        Err(FormatError::EmptyTemplate)
    );
}

#[test]
fn plural_forms_fall_back_to_other() {
    let template = plural(&[(PluralCategory::Other, "{count} things")]);
    assert_eq!(
        crate::i18n::formatting::format_template(
            &template,
            &locale("en"),
            &arguments(&[("count", json!(2))]),
        )
        .unwrap(),
        "2 things"
    );
}
