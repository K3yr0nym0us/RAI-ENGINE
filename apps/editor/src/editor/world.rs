//! Ajustes de mundo de la escena activa (barra lateral derecha).
//!
//! El motor es la fuente de verdad: al arrancar/cambiar de escena se pide un
//! `export_save_snapshot` y se leen sus `world`. Cada control envía el comando
//! `set_*` correspondiente y actualiza el estado de forma optimista.

mod command;
mod settings;
mod sync;
#[cfg(test)]
mod tests;
mod tiers;

pub use settings::{Camera2d, WorldSettings};
pub use tiers::{
    MsaaTier, REFLECTION_DEBUG_VIEWS, ReflectionTier, ShadowTier, SsaaTier, TextureTier,
    normalize_debug_view,
};

pub(super) fn number(value: &serde_json::Value, key: &str) -> Option<f64> {
    value.get(key).and_then(serde_json::Value::as_f64)
}

pub(super) fn boolean(value: &serde_json::Value, key: &str) -> Option<bool> {
    value.get(key).and_then(serde_json::Value::as_bool)
}

pub(super) fn sun_cardinal(value: &str) -> &'static str {
    match value {
        "north" => "north",
        "west" => "west",
        "south" => "south",
        _ => "east",
    }
}
