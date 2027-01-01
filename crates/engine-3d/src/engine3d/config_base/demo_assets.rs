//! Demo scene textures and parkour primitive spawners.

use super::*;

/// Ruta relativa de la textura demo de ladrillo dentro de `texture-library`.
pub(super) const BRICK_DEMO_TEXTURE: &str = "texture-library/masonry/Brick Wall-2.jpg";
/// Ruta relativa de la textura demo del balón dentro de `texture-library`.
pub(super) const FOOTBALL_DEMO_TEXTURE: &str = "texture-library/organic/Football-1.jpg";

impl State {
    /// Carpeta del motor que contiene `texture-library` (dev: `assets/`;
    /// empaquetado: carpeta junto al exe/build que contiene `texture-library/`).
    /// Se busca subiendo desde el ejecutable: los tests corren desde
    /// `target/debug/deps`, así que la profundidad exacta no es fija.
    pub(super) fn resolve_engine_assets_dir() -> Option<std::path::PathBuf> {
        fn has_demo_textures(base: &std::path::Path) -> bool {
            base.join(BRICK_DEMO_TEXTURE).is_file() || base.join(FOOTBALL_DEMO_TEXTURE).is_file()
        }

        // Build de juego / Android: assets extraídos junto al build
        // (`<build>/assets/texture-library/...`) o la librería junto al build.
        if let Some(build_dir) = rai_engine_core::startup_config::build_dir() {
            for base in [build_dir.join("assets"), build_dir] {
                if has_demo_textures(&base) {
                    return Some(base);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                for base in [parent.join("assets"), parent.to_path_buf()] {
                    if has_demo_textures(&base) {
                        return Some(base);
                    }
                }
            }
            for dir in exe.ancestors().take(6) {
                for base in [dir.join("assets"), dir.to_path_buf()] {
                    if has_demo_textures(&base) {
                        return Some(base);
                    }
                }
            }
        }
        // Los binarios de test pueden vivir fuera del árbol del workspace.
        let manifest_assets =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        if has_demo_textures(&manifest_assets) {
            return Some(manifest_assets);
        }
        None
    }

    /// Sube `Brick Wall-2.jpg` al array de texturas y devuelve su índice.
    pub fn ensure_brick_texture(&mut self) -> Option<usize> {
        if let Some(idx) = self.parkour_wall_tex_idx {
            return Some(idx);
        }
        // Tras «Limpiar escena» se descarta el índice, pero no la capa GPU:
        // la reutilizamos en vez de empaquetar la misma imagen otra vez.
        let layer = if let Some(layer) = self.parkour_wall_layer {
            layer
        } else {
            let path = Self::resolve_engine_assets_dir()?.join(BRICK_DEMO_TEXTURE);
            let img = crate::engine3d::assets::image_decode::decode_image_file(&path)?.to_rgba8();
            let (w, h) = img.dimensions();
            let layer = self
                .texture_array
                .pack(&self.vulkan, img.as_raw(), w, h)
                .ok()?;
            self.parkour_wall_layer = Some(layer);
            layer
        };
        let idx = self
            .tex_layers
            .iter()
            .position(|&l| l == layer)
            .unwrap_or_else(|| {
                self.tex_layers.push(layer);
                self.tex_layers.len() - 1
            });
        self.parkour_wall_tex_idx = Some(idx);
        Some(idx)
    }

    /// Sube `Football-1.jpg` al array de texturas y devuelve su índice.
    pub fn ensure_football_texture(&mut self) -> Option<usize> {
        if let Some(idx) = self.ball_tex_idx {
            return Some(idx);
        }
        let layer = if let Some(layer) = self.ball_layer {
            layer
        } else {
            let path = Self::resolve_engine_assets_dir()?.join(FOOTBALL_DEMO_TEXTURE);
            let img = crate::engine3d::assets::image_decode::decode_image_file(&path)?.to_rgba8();
            let (w, h) = img.dimensions();
            let layer = self
                .texture_array
                .pack(&self.vulkan, img.as_raw(), w, h)
                .ok()?;
            self.ball_layer = Some(layer);
            layer
        };
        let idx = self
            .tex_layers
            .iter()
            .position(|&l| l == layer)
            .unwrap_or_else(|| {
                self.tex_layers.push(layer);
                self.tex_layers.len() - 1
            });
        self.ball_tex_idx = Some(idx);
        Some(idx)
    }

    /// Malla cilíndrica compartida de los obstáculos.
    fn ensure_parkour_cylinder_mesh(&mut self) -> usize {
        if let Some(idx) = self.parkour_cylinder_mesh_idx {
            return idx;
        }
        let idx = self.meshes.len();
        self.meshes
            .push(crate::engine3d::mesh::create_cylinder(&self.vulkan, 20));
        self.parkour_cylinder_mesh_idx = Some(idx);
        idx
    }

    /// Cilindro de la pista de parkour: misma caja y física que una caja del editor.
    pub fn spawn_parkour_cylinder(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> EntityId {
        let label = self
            .resolve_entity_display_name(name, rai_engine_core::editor_defaults::entity_label::BOX);
        let mesh_idx = self.ensure_parkour_cylinder_mesh();
        let tex_idx = self.ensure_editor_box_gpu_assets().1;
        let id = self.world.spawn(Some(&label));
        self.world.insert(id, MeshComponent { mesh_idx, tex_idx });
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = glam::Vec3::from_array(position);
            t.scale = glam::Vec3::from_array(scale);
        }
        let half = scale.map(|value| value.abs() * 0.5);
        self.physics
            .set_entity_physics(id, true, "static", position, glam::Quat::IDENTITY, half);
        self.entity_colision.insert(id, true);
        self.scenario_entities.push(id);
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "model".to_string(),
                path: "[ParkourCylinder]".to_string(),
                visual_model_path: None,
                entity_category: Some("object".to_string()),
                box_shape: None,
                merged_mesh: None,
            },
        );
        self.push_remove_entity_undo(id);
        id
    }

    /// Muro de la pista de parkour: caja del editor con textura de ladrillo.
    pub fn spawn_parkour_wall(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> EntityId {
        let label = self
            .resolve_entity_display_name(name, rai_engine_core::editor_defaults::entity_label::BOX);
        let (mesh_idx, _) = self.ensure_editor_box_gpu_assets();
        let tex_idx = self.ensure_brick_texture().unwrap_or_else(|| {
            log::warn!("[parkour] textura de ladrillo no disponible; se usa el blanco");
            self.ensure_editor_box_gpu_assets().1
        });
        let id = self.world.spawn(Some(&label));
        self.world.insert(id, MeshComponent { mesh_idx, tex_idx });
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = glam::Vec3::from_array(position);
            t.scale = glam::Vec3::from_array(scale);
        }
        let half = scale.map(|value| value.abs() * 0.5);
        self.physics
            .set_entity_physics(id, true, "static", position, glam::Quat::IDENTITY, half);
        self.entity_colision.insert(id, true);
        self.scenario_entities.push(id);
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "model".to_string(),
                path: "[ParkourWall]".to_string(),
                visual_model_path: None,
                entity_category: Some("environment".to_string()),
                box_shape: None,
                merged_mesh: None,
            },
        );
        self.push_remove_entity_undo(id);
        id
    }
}
