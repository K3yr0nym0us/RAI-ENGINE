//! UI HUD del jugador (editor 3D): texto, botones, imágenes, objetos y el
//! pase egui del juego (`egui_hud`), único camino de dibujo/interacción en
//! play y preview (salvo Object, cuyo polígono sigue en NDC).

pub mod button;
pub mod common;
pub mod config;
pub mod defaults;
pub mod edit;
pub mod egui_hud;
pub mod egui_textures;
pub mod font;
pub mod hud;
pub mod hud_layers;
pub mod hud_props;
pub mod hud_undo;
pub mod image;
pub mod life;
pub mod life_egui;
pub mod menu;
pub mod ndc_draw;
pub mod object;
pub mod screens;
pub mod text_input;

pub use config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};
pub use rai_engine_core::player_ui::text_input::PlayerUiTextDrag;
