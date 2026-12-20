//! Ratón: press, move y release con resize/arrastre.
//!
//! Expande los métodos de este grupo dentro del `impl State` del motor.

mod hit_test;
mod mouse_down;
mod mouse_move;
mod mouse_up;

#[doc(hidden)]
#[macro_export]
macro_rules! __rai_player_ui_text_drag {
    () => {
        $crate::__rai_player_ui_text_drag_hit_test!();
        $crate::__rai_player_ui_text_drag_mouse_down!();
        $crate::__rai_player_ui_text_drag_mouse_move!();
        $crate::__rai_player_ui_text_drag_mouse_up!();
    };
}
