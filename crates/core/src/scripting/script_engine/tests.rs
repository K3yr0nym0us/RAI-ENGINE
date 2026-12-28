use super::*;
use crate::i18n::{Catalog, CatalogEntry, CatalogSet, LocaleId, MessageTemplate, PluralCategory};
use crate::scripting::api::{ScriptEngineProfile, wrap_user_source};

mod console_limits;
mod entity_api;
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

#[test]
fn reloading_a_script_runs_the_new_code_per_entity() {
    use crate::scripting::script_cmd::ScriptCmd;

    fn logs(engine: &mut ScriptEngine) -> Vec<String> {
        let mut messages: Vec<String> = engine
            .tick(0.016, &Default::default(), None)
            .into_iter()
            .filter_map(|cmd| match cmd {
                ScriptCmd::Log { message } => Some(message),
                _ => None,
            })
            .collect();
        messages.sort();
        messages
    }

    let source = |text: &str| format!(r#"fn update(entity, dt) {{ engine.log("{text}"); }}"#);
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    engine.attach_script(1, "a.rhai", &source("old")).unwrap();
    engine.attach_script(2, "a.rhai", &source("other")).unwrap();
    assert_eq!(logs(&mut engine), ["old", "other"]);

    engine.attach_script(1, "a.rhai", &source("new")).unwrap();
    assert_eq!(logs(&mut engine), ["new", "other"]);
    assert_eq!(engine.scripts[&1].len(), 1);
}

#[test]
fn scripts_are_identified_by_id_not_by_their_display_label() {
    use crate::scripting::script_cmd::ScriptCmd;

    fn logs(engine: &mut ScriptEngine) -> Vec<String> {
        let mut messages: Vec<String> = engine
            .tick(0.016, &Default::default(), None)
            .into_iter()
            .filter_map(|cmd| match cmd {
                ScriptCmd::Log { message } => Some(message),
                _ => None,
            })
            .collect();
        messages.sort();
        messages
    }

    let source = |text: &str| format!(r#"fn update(entity, dt) {{ engine.log("{text}"); }}"#);
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    // Two different scripts can share a display label; their ids keep both.
    engine.attach_script(1, "scr_a", &source("first")).unwrap();
    engine.attach_script(1, "scr_b", &source("second")).unwrap();
    assert_eq!(logs(&mut engine), ["first", "second"]);

    // Updating one id replaces only that script.
    engine
        .attach_script(1, "scr_a", &source("changed"))
        .unwrap();
    assert_eq!(logs(&mut engine), ["changed", "second"]);
    assert_eq!(engine.scripts[&1].len(), 2);
}

#[test]
fn only_an_undefined_callback_counts_as_missing() {
    let engine = rhai::Engine::new();
    let ast = engine.compile("fn update() { nope(); }").unwrap();
    let call = |name: &str| {
        engine
            .call_fn::<()>(&mut rhai::Scope::new(), &ast, name, ())
            .unwrap_err()
    };
    assert!(super::control::is_missing_callback(
        &call("on_start"),
        "on_start"
    ));
    assert!(!super::control::is_missing_callback(
        &call("update"),
        "update"
    ));
}

#[test]
fn scripts_look_up_other_entities_by_id() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    let mut world = crate::scripting::ScriptWorld::default();
    world.add(7, [1.0, 2.0, 3.0]);
    world.set_player(Some(7));
    engine.set_world(world);

    let (value, _) = engine
        .eval_console_snippet(
            r#"let p = engine.get_position(7);
               [p.z, engine.player_id(), engine.get_position(9) == ()]"#,
        )
        .unwrap();
    assert_eq!(value.unwrap(), "[3.0, 7, true]");
    let error = engine
        .eval_console_snippet(r#"engine.find_entity("Door")"#)
        .unwrap_err();
    assert!(error.to_string().contains("find_entity"), "{error}");
}

#[test]
fn variables_and_inventory_are_shared_until_play_resets_them() {
    use crate::scripting::script_cmd::ScriptCmd;

    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    engine.register_item("itm_key", "Key");
    let mut run = |source: &str| engine.eval_console_snippet(source).unwrap();
    run(r#"engine.set_var("open", true); engine.give_item("itm_key", 2);"#);
    let (value, commands) = run(
        r#"[engine.get_var("open"), engine.take_item("itm_key", 3), engine.take_item("itm_key", 2),
            engine.item_count("itm_key"), engine.get_var("none") == ()]"#,
    );
    assert_eq!(value.unwrap(), "[true, false, true, 0, true]");
    assert!(matches!(
        &commands[..],
        [ScriptCmd::ShowInventory { view }] if view.slots == [Default::default()]
    ));
    // An unregistered item id is ignored.
    run(r#"engine.give_item("Key", 1);"#);
    assert_eq!(
        engine
            .eval_console_snippet(r#"engine.item_count("Key")"#)
            .unwrap()
            .0
            .unwrap(),
        "0"
    );

    engine.reset_game_state();
    let (value, _) = engine
        .eval_console_snippet(r#"engine.get_var("open") == ()"#)
        .unwrap();
    assert_eq!(value.unwrap(), "true");
}

#[test]
fn level_functions_are_3d_and_accept_mixed_numbers() {
    use crate::scripting::script_cmd::ScriptCmd;

    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let (_, commands) = engine
        .eval_console_snippet(
            "engine.teleport(3, 1, 2.5, -4); engine.restart_level(); engine.load_scene(7);",
        )
        .unwrap();
    assert!(matches!(
        commands[..],
        [
            ScriptCmd::Teleport {
                id: 3,
                position: [1.0, 2.5, -4.0]
            },
            ScriptCmd::RestartLevel,
            ScriptCmd::LoadScene { scene_id: 7 }
        ]
    ));
}
