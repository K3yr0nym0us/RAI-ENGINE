//! Tipos y constantes compartidos para edición de texto HUD.

use std::time::Duration;

use crate::player_ui::config::{PlayerUiImage, PlayerUiResizeHandle, PlayerUiTextBox, UiHudRect};

#[derive(Clone, Debug)]
pub enum PlayerUiTextDrag {
    Move {
        id: u32,
        start_mouse: [f32; 2],
        start_center: [f32; 2],
    },
    Resize {
        id: u32,
        handle: PlayerUiResizeHandle,
        start_mouse: [f32; 2],
        start_box: PlayerUiTextBox,
    },
    ButtonMove {
        id: u32,
        start_mouse: [f32; 2],
        start_center: [f32; 2],
    },
    ButtonResize {
        id: u32,
        handle: PlayerUiResizeHandle,
        start_mouse: [f32; 2],
        start_rect: UiHudRect,
        source_aspect: f32,
    },
    ImageMove {
        id: u32,
        start_mouse: [f32; 2],
        start_center: [f32; 2],
    },
    ImageResize {
        id: u32,
        handle: PlayerUiResizeHandle,
        start_mouse: [f32; 2],
        start_image: PlayerUiImage,
    },
    ObjectMove {
        id: u32,
        start_mouse: [f32; 2],
        start_vertices: Vec<[f32; 2]>,
    },
    LifeBarMove {
        id: u32,
        start_mouse: [f32; 2],
        start_center: [f32; 2],
    },
    LifeBarResize {
        id: u32,
        handle: PlayerUiResizeHandle,
        start_mouse: [f32; 2],
        start_rect: UiHudRect,
        source_aspect: f32,
    },
    /// Arrastrar la posición de un elemento común (text input/range/select/
    /// radio) en edición HUD: solo mueve el centro (con snap a grilla con
    /// Shift, como el resto de elementos). Pulsar en edición nunca cambia el
    /// valor/opción del elemento; eso es cosa del play.
    CommonMove {
        target: PlayerUiHitTarget,
        start_mouse: [f32; 2],
        start_center: [f32; 2],
    },
    /// Ctrl+click: la marca del elemento ya se alternó al pulsar (down); este
    /// drag vacío consume el gesto para que el release no vuelva a
    /// seleccionar en simple (borrando el resto de marcas) ni mueva nada.
    MarkOnly,
    /// Arrastrar un elemento marcado con más de uno marcado: todos los
    /// miembros se mueven por el mismo delta (el del líder, con snap a
    /// grilla con Shift aplicado solo al líder).
    GroupMove {
        leader: PlayerUiHitTarget,
        start_mouse: [f32; 2],
        leader_start_center: [f32; 2],
        leader_width: f32,
        leader_height: f32,
        /// Snap del líder como rect (no centroide de objeto): con el bbox
        /// de grupo como «líder» virtual el snap usa su centro/tamaño.
        leader_is_object: bool,
        members: Vec<PlayerUiGroupMemberStart>,
    },
    /// Redimensionar el grupo desde una esquina del bbox envolvente: todos
    /// los miembros escalan posición y tamaño desde la esquina opuesta
    /// (ancla), con clamp de mínimos por elemento.
    GroupResize {
        handle: PlayerUiResizeHandle,
        start_mouse: [f32; 2],
        start_bbox: UiHudRect,
        members: Vec<PlayerUiGroupMemberStart>,
    },
}

/// Posición inicial de un miembro del drag de grupo (centro para los
/// elementos con rect; vértices para los objetos poligonales).
#[derive(Clone, Debug)]
pub struct PlayerUiGroupMemberStart {
    pub target: PlayerUiHitTarget,
    pub start_center: [f32; 2],
    pub start_width: f32,
    pub start_height: f32,
    pub start_vertices: Vec<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerUiHitTarget {
    Image(u32),
    Button(u32),
    Object(u32),
    Text(u32),
    TextInput(u32),
    Range(u32),
    Select(u32),
    Radio(u32),
    LifeBar(u32),
}

pub const DEFAULT_BOX_W: f32 = 0.36;
pub const DEFAULT_BOX_H: f32 = 0.09;
pub const MIN_BOX_W: f32 = 0.06;
pub const MIN_BOX_H: f32 = 0.03;
pub const HANDLE_RADIUS: f32 = 0.016;
pub const DOUBLE_CLICK: Duration = Duration::from_millis(420);
pub const DRAG_THRESHOLD_PX: f32 = 4.0;
pub const CARET_BLINK_PERIOD_MS: u64 = 1060;
pub const CARET_BLINK_ON_MS: u64 = 530;
pub const MAX_TEXT_CHARS: usize = 512;
