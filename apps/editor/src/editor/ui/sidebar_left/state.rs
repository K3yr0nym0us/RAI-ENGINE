use crate::editor::assets::AssetKind;
use crate::editor::ui::number_draft::NumberDraft;

use super::interaction_tooltips;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Scenes,
    Camera,
    Resources,
    UserInterface,
    Tools,
    Controls,
    Git,
}

impl Section {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Scenes => "scenes",
            Self::Camera => "camera",
            Self::Resources => "resources",
            Self::UserInterface => "ui",
            Self::Tools => "tools",
            Self::Controls => "controls",
            Self::Git => "git",
        }
    }

    /// Maps a documented assistant panel key (`OPEN_ACCORDION:<key>`).
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "scenes" => Some(Self::Scenes),
            "camera" => Some(Self::Camera),
            "resources" => Some(Self::Resources),
            "ui" => Some(Self::UserInterface),
            "herramientas" | "tools" => Some(Self::Tools),
            "controles" | "controls" => Some(Self::Controls),
            "git" => Some(Self::Git),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct SidebarLeftState {
    /// «Life»: maximum life input unlocked (never saved, locked by default).
    pub(crate) life_max_unlocked: bool,
    pub(crate) life_max_draft: crate::editor::ui::components::NumberDraft,
    pub(super) open_section: Option<Section>,
    pub(super) open_sub: Option<&'static str>,
    /// Open category sub-accordion inside Resources → Sounds.
    pub(super) open_sound_category: Option<&'static str>,
    pub(super) cam_x: NumberDraft,
    pub(super) cam_y: NumberDraft,
    pub(super) cam_zoom: NumberDraft,
    pub(super) cam3_x: NumberDraft,
    pub(super) cam3_y: NumberDraft,
    pub(super) cam3_z: NumberDraft,
    pub(super) cam3_yaw: NumberDraft,
    pub(super) cam3_fov: NumberDraft,
    pub(super) cam3_frustum: NumberDraft,
    pub(super) cam3_clip: NumberDraft,
    pub(super) cam_filter_pixel_scale: NumberDraft,
    pub(super) cam_filter_vhs_intensity: NumberDraft,
    pub(super) cam_filter_blur_radius: NumberDraft,
    pub(super) cam_filter_border_thickness: NumberDraft,
    pub(crate) active_tool: Option<&'static str>,
    pub(crate) box_shape_tool: BoxShapeToolState,
    /// Native figure-picker window open (auxiliary, coexists with the editor).
    pub(crate) shapes_window_open: bool,
    /// A figure is being aimed in the viewport; the picker hides meanwhile.
    pub(crate) figure_placing: bool,
    /// A figure was picked or an entity menu opened: the host moves the cursor
    /// to the viewport centre once.
    pub(crate) viewport_cursor_warp: bool,
    /// Globalización pendiente: la modal nativa confirma antes de enviar el comando.
    pub(crate) globalize_model: Option<GlobalizeModelDraft>,
    /// Scope change of a User Interface row awaiting confirmation.
    pub(crate) ui_scope: Option<crate::editor::ui_scope::UiScopeDraft>,
    /// Modal nativa «Cargar desde otra escena» abierta (lista de recursos ajenos).
    pub(crate) load_from_scene_open: bool,
    /// Categoría de la pestaña que abrió «Cargar desde otra escena»: la modal
    /// lista solo modelos de esa categoría (`None` = sin filtro).
    pub(crate) load_from_scene_category: Option<String>,
    /// Cambio de escena pendiente de confirmar en la modal nativa.
    pub(crate) pending_scene_switch: Option<SceneSwitchDraft>,
    /// «Limpiar escena» pendiente de confirmar en la modal nativa.
    pub(crate) pending_clear_scene: bool,
    /// Recurso pendiente de borrar; la modal nativa pide confirmación.
    pub(crate) pending_remove_asset: Option<RemoveAssetDraft>,
    /// Detalle ligero de la fuente seleccionada en Recursos → Fuentes.
    pub(crate) font_details: Option<crate::editor::assets::AssetEntry>,
    /// Familia egui registrada para la muestra; se conserva entre frames.
    pub(crate) font_preview: Option<FontPreviewCache>,
    /// Escena pendiente de borrar; la modal nativa confirma (o avisa si es la única).
    pub(crate) pending_delete_scene: Option<DeleteSceneDraft>,
    /// Creación de escena pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_create_scene: Option<CreateSceneDraft>,
    /// Pantalla UI pendiente de borrar; la ventana nativa pide confirmación.
    pub(crate) pending_delete_ui_screen: Option<DeleteUiScreenDraft>,
    /// Creación de pantalla UI pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_create_ui_screen: Option<CreateUiScreenDraft>,
    /// Renombrado de menú UI pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_rename_ui_screen: Option<RenameUiScreenDraft>,
    /// Script Rhai de una pantalla UI Menu en edición.
    pub(crate) ui_screen_script: Option<UiScreenScriptDraft>,
    /// Borrador que edita la ventana nativa de definición de tooltip (se abre
    /// desde la vista Tooltips de las propiedades de la entidad).
    pub(crate) tooltip_draft: interaction_tooltips::TooltipDraft,
    /// Abre la ventana nativa coexistente con el formulario del tooltip.
    pub(crate) tooltip_modal_open: bool,
    /// Editor nativo del script asignado al tooltip (nombre, fuente).
    pub(crate) tooltip_script_editor: Option<(String, String)>,
    /// Confirmación de quitar el script/nodo del tooltip.
    pub(crate) pending_remove_tooltip_script: bool,
    /// Selector de blueprints abierto en su ventana nativa.
    pub(crate) quick_build_open: bool,
    /// Selector de forma de terraformación abierto en su ventana nativa.
    pub(crate) terraform_picker_open: bool,
    /// Object sculpt brush settings; its picker shares the terrain picker's window slot.
    pub(crate) sculpt: crate::editor::ui::sculpt_modal::SculptToolState,
    /// Geometry cut tool settings; its window shares the terrain picker's slot.
    pub(crate) cut: crate::editor::ui::cut_modal::CutToolState,
    /// Pestaña activa del selector de blueprints (persiste entre frames).
    pub(crate) quick_build_tab: usize,
    /// Biblioteca de modelos abierta en su ventana nativa.
    pub(crate) model_library_open: bool,
    /// Pestaña activa de la biblioteca de modelos (persiste entre frames).
    pub(crate) model_library_tab: usize,
    /// Ventana nativa «Crear entidad» abierta (rejilla de tarjetas; al elegir
    /// un recurso crea la entidad y se cierra).
    pub(crate) create_entity_open: bool,
    /// Pestaña activa de «Crear entidad» (índice del catálogo, persiste).
    pub(crate) create_entity_tab: usize,
    /// Pack abierto dentro de «Crear entidad» (vista interna drill-down).
    pub(crate) create_entity_open_pack: Option<CreateEntityPackView>,
    /// Borrado de blueprint pendiente de confirmar en la ventana nativa.
    pub(crate) quick_build_delete: Option<QuickBuildDeleteDraft>,
    /// Script de blueprint abierto en su ventana nativa.
    pub(crate) blueprint_script:
        Option<crate::editor::ui::blueprint_scripts_modal::BlueprintScriptDraft>,
    /// Propiedades de un blueprint de worldgen abiertas en su ventana nativa.
    pub(crate) blueprint_properties:
        Option<crate::editor::ui::blueprint_properties_modal::BlueprintPropertiesDraft>,
    /// Script de escena abierto en su ventana nativa (id de escena).
    pub(crate) scene_script_open: Option<u64>,
    /// Código del editor; `None` hasta que llega el `project_state` con el script.
    pub(crate) scene_script_source: Option<String>,
}

/// Carga de la fuente de la muestra, identificada por su ruta y familia egui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FontPreviewCache {
    pub path: String,
    pub family: Option<String>,
    pub error: Option<String>,
}

/// Pantalla UI que el usuario quiere borrar (HUD o menú).
pub(crate) struct DeleteUiScreenDraft {
    pub scope: String,
    pub id: String,
    pub name: String,
}

/// Nombre inicial para la pantalla UI nueva (HUD o menú).
pub(crate) struct CreateUiScreenDraft {
    pub scope: String,
    pub name: String,
    pub default_name: String,
}

/// Menú UI que se va a renombrar en la ventana nativa.
pub(crate) struct RenameUiScreenDraft {
    pub id: String,
    pub name: String,
}

/// Script Rhai controlador de una pantalla UI Menu.
pub(crate) struct UiScreenScriptDraft {
    pub scope: String,
    pub id: String,
    pub name: String,
    pub source: String,
    pub open_key: String,
    /// `Some(id)` cuando el script es de un botón concreto.
    pub element_id: Option<u32>,
    /// Tipo del elemento con script (`"button"`/`"life_bar"`); `None` = pantalla.
    pub element_kind: Option<String>,
}

/// Blueprint a borrar ( datos sin serializar ) y nº de entidades vinculadas.
pub(crate) struct QuickBuildDeleteDraft {
    pub blueprint: serde_json::Value,
    pub linked_count: usize,
}

/// Nombre inicial para la escena nueva; la ventana nativa lo deja editar.
pub(crate) struct CreateSceneDraft {
    pub name: String,
    pub default_name: String,
}

/// Escena que el usuario quiere borrar. `blocked` indica que es la única del
/// proyecto: la ventana nativa muestra el aviso en vez de la confirmación.
pub(crate) struct DeleteSceneDraft {
    pub id: u64,
    pub name: String,
    pub blocked: bool,
}

/// Recurso que el usuario quiere borrar; la modal nativa confirma antes de
/// enviar el comando `remove_*` al motor.
pub(crate) struct RemoveAssetDraft {
    /// `None` for a texture of the user's, which only the editor knows.
    pub kind: Option<AssetKind>,
    /// `model_id` of a model, id of a library resource or of a texture.
    pub id: String,
    pub name: String,
}

/// Escena destino del cambio pendiente; la modal nativa confirma antes de cargar.
pub(crate) struct SceneSwitchDraft {
    pub id: u64,
    pub name: String,
}

/// Modelo que el usuario quiere convertir en global; la modal nativa explica
/// que pasará a estar disponible en todas las escenas.
pub(crate) struct GlobalizeModelDraft {
    pub model_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntityKind {
    Character,
    Environment,
    Object,
    Weapon,
    Projectile,
    Animal,
    Creature,
}

/// Pack abierto dentro de la ventana «Crear entidad» (vista interna).
#[derive(Debug, Clone)]
pub(crate) struct CreateEntityPackView {
    pub model_id: String,
    pub name: String,
    pub kind: EntityKind,
}

#[derive(Debug, Clone)]
pub(crate) struct BoxShapeToolState {
    /// Selected shape kind; `None` means no figure selected yet.
    pub shape: Option<String>,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    pub color_r: f32,
    pub color_g: f32,
    pub color_b: f32,
    pub texture_path: String,
    pub repeat_u: f32,
    pub repeat_v: f32,
    pub steps: i32,
    pub collision: bool,
    pub snap: bool,
    pub name: String,
    /// Euler rotation in degrees (X, Y, Z). Y is vertical.
    pub rotation_deg: [f32; 3],
}

impl Default for BoxShapeToolState {
    fn default() -> Self {
        Self {
            shape: None,
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            color_r: 0.82,
            color_g: 0.82,
            color_b: 0.82,
            texture_path: String::new(),
            repeat_u: 1.0,
            repeat_v: 1.0,
            steps: 6,
            collision: true,
            snap: false,
            name: "Figure".to_string(),
            rotation_deg: [0.0, 0.0, 0.0],
        }
    }
}

impl SidebarLeftState {
    /// Opens the accordion requested by the assistant command catalog.
    /// Returns `false` when the key is not part of the documented catalog.
    pub(crate) fn open_section_key(&mut self, key: &str) -> bool {
        // La clave «Crear entidad» abre la ventana nativa de tarjetas, como el
        // botón del sidebar.
        if key == "entities" {
            self.create_entity_open = true;
            self.create_entity_open_pack = None;
            return true;
        }
        let Some(section) = Section::from_key(key) else {
            return false;
        };
        self.open_section = Some(section);
        self.open_sub = None;
        self.open_sound_category = None;
        true
    }

    pub(super) fn toggle_section(&mut self, section: Section) {
        if self.open_section == Some(section) {
            self.open_section = None;
        } else {
            self.open_section = Some(section);
            self.open_sub = None;
            self.open_sound_category = None;
        }
    }

    #[cfg(test)]
    pub(super) fn toggle_sub(&mut self, id: &'static str) {
        self.open_sub = if self.open_sub == Some(id) {
            None
        } else {
            Some(id)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_section_resets_open_sound_category() {
        let mut state = SidebarLeftState::default();

        state.toggle_section(Section::Resources);
        state.open_sound_category = Some("weapons");
        state.toggle_section(Section::Camera);

        assert_eq!(state.open_section, Some(Section::Camera));
        assert_eq!(state.open_sound_category, None);
    }
}
