use egui::Id;

/// Cambios que produjo el pase egui, a aplicar sobre el `State` ya fuera
/// del cierre (el ctx egui no puede pedir prestados los mapas). Los
/// callbacks de script se disparan en ese momento, una sola vez.
pub(super) enum HudAction {
    /// Click de ratón al soltar sobre el elemento (botón por clave, o
    /// Text/Image/Object por id, como el viejo `menu_click_at`).
    UiClick(String),
    TextChanged {
        screen_key: String,
        id: u32,
        value: String,
    },
    RangeChanged {
        screen_key: String,
        id: u32,
        value: f32,
    },
    SelectChanged {
        screen_key: String,
        id: u32,
        index: usize,
    },
    RadioChanged {
        screen_key: String,
        id: u32,
        index: usize,
    },
}

#[derive(Default)]
pub(super) struct HudOutcome {
    pub(super) actions: Vec<HudAction>,
    pub(super) focused_text_input: Option<u32>,
    pub(super) focused_widget_id: Option<Id>,
    pub(super) hovered_button_key: Option<String>,
    pub(super) cursor_icon: Option<egui::CursorIcon>,
    pub(super) copied_texts: Vec<String>,
}
