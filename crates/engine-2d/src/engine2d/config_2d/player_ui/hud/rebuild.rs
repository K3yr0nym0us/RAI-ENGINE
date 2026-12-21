use crate::engine2d::engine::State;
use crate::engine2d::gizmo;

impl State {
    /// Rebuild completo: resetea atlas y caché de texturas (alta/baja/edición de texto).
    pub fn rebuild_player_ui_overlay(&mut self) {
        self.rebuild_player_ui_overlay_inner(true);
    }

    /// Preview en vivo durante arrastre: conserva atlas + UV en caché (sin releer PNG cada frame).
    pub fn rebuild_player_ui_overlay_live(&mut self) {
        self.rebuild_player_ui_overlay_inner(false);
    }

    fn rebuild_player_ui_overlay_inner(&mut self, reset_atlas: bool) {
        // Inicializa/actualiza las fases runtime en el mismo instante del
        // rebuild (dt=0): alta, cierre de menú o cambio de visibilidad no
        // esperan un frame para entrar/salir.
        if self.preview_playing {
            let _ = self.advance_player_ui_animations(0.0);
        }
        // Capas de render en orden (jugador debajo, menú encima en play con
        // menú abierto): el cinturón, la vida y el crosshair del jugador no
        // desaparecen bajo el menú. La interacción no cambia: el hit-test de
        // `menu.rs`/`common_play.rs` solo apunta a la pantalla de menú
        // abierta, así que la capa del jugador se dibuja sin recibir clicks.
        let layer_keys = self.player_ui_render_screen_layers();
        if layer_keys.is_empty() {
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.player_ui_glyph_instances.clear();
            return;
        }

        let _ = reset_atlas;

        let Some(prepared) = self.prepare_player_ui_hud_layers(layer_keys) else {
            return;
        };
        self.draw_player_ui_hud_layers(prepared);
    }
}
