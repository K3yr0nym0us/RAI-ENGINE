//! Entity animation and retarget commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "set_animation_root_motion",
    "set_retarget_source",
    "remove_retarget_source",
    "set_piece_animation",
    "remove_piece_animation",
    "play_piece_animation",
    "stop_piece_animation",
    "scrub_piece_animation",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AnimationCommand {
    /// Activa/desactiva el root motion de un clip embebido (checkbox del inspector).
    SetAnimationRootMotion {
        id: u32,
        animation_id: String,
        enabled: bool,
    },
    /// Envía una animación de un personaje a otro: fija la fuente de
    /// retarget humanoid de la entidad destino por clave durable de modelo
    /// (`source_model_id`), de modo que los clips de la fuente (también los
    /// que el destino no tiene) se reproducen retargeteados. El resultado
    /// llega como `animation_retarget_result`.
    SetRetargetSource {
        target_id: u32,
        source_model_id: String,
        clip_id: String,
        #[serde(default)]
        clip_root_motion: Option<bool>,
    },
    /// Quita un clip transferido por retarget de la entidad destino, o todos
    /// sus envíos retarget cuando `clip_id` es `None`/vacío. `source_model_id`
    /// se acepta por simetría de identificación (opcional, no filtra: el clip
    /// enviado es único por nombre en la entidad). Responde por
    /// `animation_retarget_result`.
    RemoveRetargetSource {
        target_id: u32,
        #[serde(default)]
        source_model_id: Option<String>,
        #[serde(default)]
        clip_id: Option<String>,
    },
    /// Upsert a scene piece animation clip (door, lid, drawer...).
    SetPieceAnimation {
        clip: crate::engine3d::config_3d::piece_animation::PieceAnimationClip,
        /// Record an undo step (editor timeline edits). Defaults to true.
        #[serde(default)]
        track_undo: Option<bool>,
    },
    /// Remove a piece animation clip by stable id.
    RemovePieceAnimation {
        id: String,
        #[serde(default)]
        track_undo: Option<bool>,
    },
    /// Play a piece clip forward or reverse (preview = true for the editor
    /// timeline: transforms are restored on stop).
    PlayPieceAnimation {
        clip_id: String,
        #[serde(default)]
        entity_id: Option<u32>,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        preview: bool,
    },
    /// Stop one piece clip (clip_id) or every active clip.
    StopPieceAnimation {
        #[serde(default)]
        clip_id: Option<String>,
        #[serde(default)]
        preview: bool,
    },
    /// Hold a piece clip at 	ime seconds (scrub in the editor timeline).
    ScrubPieceAnimation {
        clip_id: String,
        time: f32,
    },
}

