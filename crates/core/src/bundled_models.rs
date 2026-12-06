//! Modelos 3D empaquetados con el motor (no dependen del proyecto del usuario).

/// `model_id` estable del mesh base del jugador por defecto.
pub const DEFAULT_PLAY_CHARACTER_MODEL_ID: &str = "model_male_base_mesh";

/// Fuente FBX opcional de desarrollo para re-bakear; no se distribuye ni hace
/// falta en runtime (el `.raiasset` contiene malla, esqueleto y clips).
pub const DEFAULT_PLAY_CHARACTER_FBX: &str = "player_demo_model.fbx";

/// Bake precalculado del FBX base (misma carpeta que el `.fbx`).
pub const DEFAULT_PLAY_CHARACTER_RAIASSET: &str = "player_demo_model.raiasset";

/// Etiqueta en biblioteca de modelos / Recursos.
pub const DEFAULT_PLAY_CHARACTER_NAME: &str = "Modelo de demostración del jugador";
