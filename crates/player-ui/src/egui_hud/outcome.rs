use egui::Id;

/// Cambios que produjo el pase egui, a aplicar sobre el `State` ya fuera
/// del cierre (el ctx egui no puede pedir prestados los mapas). Los
/// callbacks de script se disparan en ese momento, una sola vez.
#[derive(Debug)]
pub enum HudAction {
    /// Click de ratón al soltar sobre el elemento (por id).
    /// Text/Image/Object por id).
    UiClick(u32),
    /// An inventory or belt slot dragged onto another one.
    SlotDrop { from: u32, to: u32 },
    /// Click on a side of a game menu setting row.
    UiStep { id: u32, direction: i32 },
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
pub struct HudOutcome {
    pub actions: Vec<HudAction>,
    pub focused_text_input: Option<u32>,
    pub focused_widget_id: Option<Id>,
    pub hovered_button_id: Option<u32>,
    pub cursor_icon: Option<egui::CursorIcon>,
    pub copied_texts: Vec<String>,
}
