//! Barra lateral izquierda: escenas funcionales, cámara y secciones visuales.

pub(super) use super::widgets;
pub(super) use crate::editor::app::{ControlSummary, PlayView};
pub(super) use crate::editor::assets::{AssetKind, AssetLists};
pub(super) use crate::editor::cli::Locale;
pub(super) use crate::editor::context::{GameStyle, ProjectContext};
pub(super) use crate::editor::scenes::SceneList;
pub(super) use crate::editor::world::Camera2d;
pub(super) use egui::{Color32, RichText};
pub(super) use egui_phosphor::regular as icons;

pub(crate) mod actions;
mod helpers;
mod layout;
mod state;
#[cfg(test)]
mod tests;

mod camera;
mod controls;
pub(crate) mod entities;
mod interaction_tooltips;
mod interface;
mod resources;
mod scenes;
mod scope_actions;
mod tools;

pub use self::layout::show;
pub use self::state::SidebarLeftState;

pub(crate) use self::actions::create_entity;
pub(crate) use self::state::{
    EntityKind, FontPreviewCache, GlobalizeModelDraft, QuickBuildDeleteDraft, RemoveAssetDraft,
    SceneSwitchDraft, UiScreenScriptDraft,
};
pub(crate) use interaction_tooltips::{
    DEMO_TOOLTIP_IDS, TooltipDraft, demo_tooltips, is_demo_tooltip, sync_command,
};

pub(in crate::editor::ui::sidebar_left) use self::actions::LeftAction;
pub(in crate::editor::ui::sidebar_left) use self::helpers::{
    belt_group_active, belt_slot_number, sub, sub_at,
};
