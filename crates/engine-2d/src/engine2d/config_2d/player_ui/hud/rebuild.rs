use crate::engine2d::engine::State;
use crate::engine2d::gizmo;
use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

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
        // Inicializa/actualiza fases runtime en el mismo instante del rebuild (dt=0).
        if self.preview_playing {
            let _ = self.advance_player_ui_animations(0.0);
        }

        // Capas de render en orden (jugador debajo, menú encima en play con menú abierto).
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.player_ui_glyph_instances.clear();
            return;
        }

        let vw = self.size.width.max(1) as f32;
        let vh = self.size.height.max(1) as f32;
        let _ = reset_atlas;
        let (fx, fy) = super::super::config::hud_layout_factors(vw, vh);

        // Solo Objects se componen en NDC (relleno/textura/gizmo). El resto lo pinta egui.
        let mut objects = Vec::new();
        for (key, _is_menu_layer) in &layers {
            let mut layer_objects: Vec<_> =
                self.player_ui_objects.get(key).cloned().unwrap_or_default();
            if !self.player_ui_edit_active {
                layer_objects.retain(|o| {
                    self.player_ui_anim_state(
                        key,
                        rai_engine_core::player_ui::HudLayerKind::Object,
                        o.id,
                    )
                    .is_some_and(|s| s.is_drawn())
                });
            }
            layer_objects.sort_by(|a, b| a.z_index.cmp(&b.z_index).then_with(|| a.id.cmp(&b.id)));
            for mut obj in layer_objects {
                if !self.player_ui_edit_active {
                    let tr = self
                        .player_ui_anim_state(
                            key,
                            rai_engine_core::player_ui::HudLayerKind::Object,
                            obj.id,
                        )
                        .map(|s| s.transform(obj.animation_config(), obj.exit_animation_config()))
                        .unwrap_or(rai_engine_core::player_ui::HudAnimationTransform::IDENTITY);
                    obj.fill_color[3] *= tr.alpha.clamp(0.0, 1.0);
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                } else if let Some(preview) = self.player_ui_edit_preview.as_ref()
                    && preview.key.0 == *key
                    && preview.key.1 == rai_engine_core::player_ui::HudLayerKind::Object
                    && preview.key.2 == obj.id
                {
                    let tr = preview.transform();
                    obj.fill_color[3] *= tr.alpha.clamp(0.0, 1.0);
                    rai_engine_core::player_ui::hud_vertices_with_transform(&mut obj.vertices, tr);
                }
                for vertex in &mut obj.vertices {
                    vertex[0] *= fx;
                    vertex[1] *= fy;
                }
                objects.push(obj);
            }
        }

        let mut verts = Vec::new();
        let effective_marked: Vec<HitTarget> = if self.player_ui_edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        for obj in &objects {
            let selected = if effective_marked.contains(&HitTarget::Object(obj.id)) {
                Some(obj.id)
            } else {
                None
            };
            super::super::object::append_object_gizmo_verts(
                &mut verts,
                std::slice::from_ref(obj),
                selected,
            );
        }
        self.player_ui_text_overlay_buffer = gizmo::build_from_vertices(&verts);

        // Reiniciar atlas/cachés: la textura de objetos se reempaqueta en cada rebuild.
        self.player_ui_text_atlas.reset();
        self.player_ui_hud_texture_cache.clear();
        self.player_ui_text_cache.clear();

        self.player_ui_glyph_instances.clear();
        for obj in &objects {
            super::super::object::append_object_hud_glyphs(
                std::slice::from_ref(obj),
                &mut self.player_ui_text_atlas,
                &mut self.player_ui_glyph_instances,
                vw,
                vh,
                &mut self.player_ui_hud_texture_cache,
            );
        }
    }
}
