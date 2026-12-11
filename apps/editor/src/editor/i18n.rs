//! Textos del editor egui resueltos con los catálogos compartidos de UI.
//!
//! La clave es el texto fuente en inglés; las traducciones viven en
//! `assets/i18n/ui/<locale>.json`.

use crate::editor::cli::Locale;
pub use rai_engine_ui::i18n::{t as tr, t_ctx};

pub struct Text {
    pub window_title: &'static str,
    pub loading_engine: &'static str,
    pub engine_error: &'static str,
    pub play_game: &'static str,
    pub debug: &'static str,
    pub debug_hint: &'static str,
    pub save: &'static str,
    pub save_project: &'static str,
    pub auto_on: &'static str,
    pub auto_off: &'static str,
    pub saving_project: &'static str,
    pub save_timeout: &'static str,
    pub save_unavailable: &'static str,
    pub save_first: &'static str,
    pub empty_log: &'static str,
    pub build_game: &'static str,
    pub building_game: &'static str,
}

pub fn text(locale: Locale) -> Text {
    Text {
        window_title: tr(locale, "RAI-ENGINE — Editor (egui)"),
        loading_engine: tr(locale, "Loading engine…"),
        engine_error: tr(locale, "The engine could not start"),
        play_game: tr(locale, "Play game"),
        debug: tr(locale, "Debug"),
        debug_hint: tr(
            locale,
            "Show colliders and editor helpers, also during play",
        ),
        save: tr(locale, "Save"),
        save_project: tr(locale, "Save project"),
        auto_on: tr(locale, "Auto (on)"),
        auto_off: tr(locale, "Auto (off)"),
        saving_project: tr(locale, "Saving project…"),
        save_timeout: tr(
            locale,
            "Save cancelled: the engine did not deliver the snapshot",
        ),
        save_unavailable: tr(locale, "The engine is not ready yet"),
        save_first: tr(locale, "Save first to enable autosave"),
        empty_log: tr(locale, "No events yet…"),
        build_game: tr(locale, "Build game"),
        building_game: tr(locale, "Building game…"),
    }
}
