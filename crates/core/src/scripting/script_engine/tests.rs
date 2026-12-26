use super::*;
use crate::i18n::{Catalog, CatalogEntry, CatalogSet, LocaleId, MessageTemplate, PluralCategory};
use crate::scripting::api::{ScriptEngineProfile, wrap_user_source};

mod console_limits;
mod i18n;
mod runtime;

pub(super) fn compile_control(profile: ScriptEngineProfile, source: &str) -> Result<(), String> {
    let mut engine = ScriptEngine::new(profile).unwrap();
    engine
        .control_ast("test_control", source, "on_keep", false)
        .map(|_| ())
}

pub(super) fn locale(value: &str) -> LocaleId {
    LocaleId::parse(value).expect("test locale should parse")
}

pub(super) fn entry(source: &str, translated: &str) -> CatalogEntry {
    CatalogEntry {
        source: source.to_owned(),
        template: MessageTemplate::text(translated),
    }
}

pub(super) fn plural_entry(source: &str, forms: &[(PluralCategory, &str)]) -> CatalogEntry {
    CatalogEntry {
        source: source.to_owned(),
        template: MessageTemplate::plural(
            forms
                .iter()
                .map(|(category, text)| (*category, (*text).to_owned()))
                .collect(),
        ),
    }
}

pub(super) fn test_catalogs() -> CatalogSet {
    let mut english = Catalog::new(locale("en"), "game");
    english.insert("hello", entry("Hello", "Hello"));
    let mut spanish = Catalog::new(locale("es"), "game");
    spanish.insert("hello", entry("Hello", "Hola"));
    CatalogSet::new(locale("en"), locale("en"), vec![english, spanish])
}

pub(super) fn plural_catalogs() -> CatalogSet {
    let source = "{count} item";
    let mut english = Catalog::new(locale("en"), "game");
    english.insert(
        "items",
        plural_entry(
            source,
            &[
                (PluralCategory::One, "{count} item"),
                (PluralCategory::Other, "{count} items"),
            ],
        ),
    );

    let mut russian = Catalog::new(locale("ru"), "game");
    russian.insert(
        "items",
        plural_entry(
            source,
            &[
                (PluralCategory::One, "{count} один"),
                (PluralCategory::Few, "{count} мало"),
                (PluralCategory::Many, "{count} много"),
                (PluralCategory::Other, "{count} другое"),
            ],
        ),
    );

    let mut arabic = Catalog::new(locale("ar"), "game");
    arabic.insert(
        "items",
        plural_entry(
            source,
            &[
                (PluralCategory::Zero, "{count} صفر"),
                (PluralCategory::One, "{count} один"),
                (PluralCategory::Two, "{count} два"),
                (PluralCategory::Few, "{count} мало"),
                (PluralCategory::Many, "{count} много"),
                (PluralCategory::Other, "{count} другое"),
            ],
        ),
    );

    CatalogSet::new(locale("en"), locale("en"), vec![english, russian, arabic])
}

pub(super) fn eval_entity_source(engine: &mut ScriptEngine, source: &str) -> rhai::Dynamic {
    let wrapped = wrap_user_source(engine.profile, source);
    let ast = engine
        .engine
        .compile(&wrapped)
        .expect("entity script should compile");
    engine
        .engine
        .eval_ast::<rhai::Dynamic>(&ast)
        .expect("entity script should evaluate")
}

#[test]
fn play_stop_brings_back_suspended_scripts_ready_to_start_again() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    engine
        .attach_script(1, "a.rhai", "fn on_start(entity) {}")
        .unwrap();
    engine.tick(0.016, &Default::default(), None);
    engine.suspend_entity(1);
    assert!(engine.entity_ids().is_empty());

    engine.reset_entity_play_state();
    assert_eq!(engine.entity_ids(), vec![1]);
    assert!(engine.scripts[&1].iter().all(|script| !script.started));

    engine.suspend_entity(1);
    engine.detach_entity(1);
    engine.reset_entity_play_state();
    assert!(engine.entity_ids().is_empty(), "a real removal is final");
}
