//! Modelos 3D empaquetados con el motor (no dependen del proyecto del usuario).

/// `model_id` estable del mesh base del jugador por defecto.
pub const DEFAULT_PLAY_CHARACTER_MODEL_ID: &str = "model_male_base_mesh";

/// Fuente GLB del jugador: se registra como `source_path` igual que un
/// modelo importado (ruta de biblioteca/visual), y el runtime sirve el
/// precocido. El GLB lleva el esqueleto humanoide completo compatible con
/// Mixamo (65 nodos: las 21 articulaciones canónicas, Spine1, 30 articulaciones
/// de dedos y 13 marcadores de fin) ajustado a la malla, así el jugador por
/// defecto puede recibir animaciones por retarget.
pub const DEFAULT_PLAY_CHARACTER_SOURCE: &str = "character/player_demo_model.glb";

/// Bake precalculado del GLB base (nombre plano de caché; vive junto a la fuente en models-library).
pub const DEFAULT_PLAY_CHARACTER_RAIASSET: &str = "player_demo_model.raiasset";

/// Etiqueta en biblioteca de modelos / Recursos.
pub const DEFAULT_PLAY_CHARACTER_NAME: &str = "Demo player model";
