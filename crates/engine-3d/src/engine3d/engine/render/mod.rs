//! Frame 3D del motor sobre Ash (Vulkan).
//!
//! `State::render` ahora graba el frame entero a través de
//! `crate::engine3d::vulkan::FrameRenderer` y presenta con el swapchain de Ash.
//! El motor 2D sigue en wgpu y no toca este archivo.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use glam::{Mat4, Vec3 as GlamVec3};
use winit::dpi::PhysicalSize;

use rai_engine_core::surface::{SurfacePresentError, SurfacePresentError::*};

use crate::engine3d::bvh::{RtMaterialGpu, RtSceneBlob, RtTriangle};
use crate::engine3d::config_3d::directional_light::light_up_for_cardinal;
use crate::engine3d::config_3d::reflection_graphics::{ReflectionDebugView, ReflectionMode};
use crate::engine3d::config_3d::shadow_cascades::{
    CascadeCamera, MAX_SHADOW_CASCADES, cascade_set,
};
use crate::engine3d::config_3d::shadow_graphics::ShadowTier;
use crate::engine3d::ecs::{MeshComponent, SurfacePbr};
use crate::engine3d::vulkan::{FrameAcquire, FrameTarget, MeshBatch, RtBatch, SkinnedBatch};

use super::{SceneUniforms, State};

/// Peso del IBL de sondas. Antes se reutilizaba `shadow_darkness` para esto; ahora
/// `light_params.y` queda exclusivamente para la oscuridad de sombra.
/// 1.0 = término físico `env * F * gloss`: el cubemap es LDR (≤1) y F ya acota el
/// aporte; un factor extra apagaba los metales (cromo/acero sin difusa propia).
const PROBE_IBL_WEIGHT: f32 = 1.0;

/// Entidad seleccionada para el frame y flag de visibilidad estricta en el forward.
/// Las que no son estrictas entran solo en el conjunto de casters del shadow map.
type StagedEntity = (
    (crate::engine3d::ecs::EntityId, usize, usize, Mat4, i32),
    bool,
);

/// Cascadas del frame, listas para volcar en `SceneUniforms` y en `FrameInput`.
struct CascadeFrame {
    /// Una matriz luz·proyección por capa del array de sombras.
    matrices: [[[f32; 4]; 4]; MAX_SHADOW_CASCADES],
    /// Borde lejano de cada cascada desde el ojo (`f32::MAX` en las inactivas).
    splits: [f32; 4],
    /// Mitad del lado de la caja ortográfica por cascada (mundo).
    extents: [f32; 4],
    /// (radio suave, fade, 1/lado, número de cascadas).
    params: [f32; 4],
    count: usize,
}

/// Secuencia de Halton para el jitter subpíxel de TAA.
fn halton(index: u32, base: u32) -> f32 {
    let mut index = index;
    let mut f = 1.0;
    let mut result = 0.0;
    while index > 0 {
        f /= base as f32;
        result += f * (index % base) as f32;
        index /= base;
    }
    result
}

pub mod batches;
pub mod frustum;
pub mod rt;
pub mod skinned;
use self::batches::*;
use self::frustum::*;
use self::rt::*;
use self::skinned::*;

/// Primera línea de un error Vulkan (el resto son sugerencias multilínea).
fn first_line(message: &str) -> &str {
    message.lines().next().unwrap_or(message)
}

/// Paso del VBO estático que se entrega al BLAS del trazado de rayos.
///
/// El BLAS lee las posiciones con este paso; el raster las lee con el binding de
/// `pipelines::static_vertex()`. Si el layout de [`crate::engine3d::mesh::GpuVertex`]
/// cambia, este paso sigue al tipo pero el binding del pipeline es un literal: un
/// desfase entre ambos dibuja bien y traza mal, sin error de compilación. El test
/// `rt_blas_vertex_stride_matches_the_gpu_layout` lo ancla a `cargo test`.
fn rt_blas_vertex_stride() -> u64 {
    std::mem::size_of::<crate::engine3d::mesh::GpuVertex>() as u64
}

/// Una pieza skinned visible recolectada en `render_into`, antes de agrupar.
/// La clave de agrupación (activo + pieza + geometría) identifica la MISMA
/// malla subida por personajes distintos: sus VBO/IBO tienen bytes idénticos
/// (misma fuente `model_assets[asset].parts[part]`), así que el draw puede
/// reutilizar los buffers del representante y variar solo la instancia
/// (matriz, material, paleta) por personaje.
struct SkinnedPiece {
    gpu_idx: usize,
    inst: crate::engine3d::mesh::SkinnedInstanceData,
    albedo: crate::engine3d::texture::AlbedoArray,
    transparent: bool,
    needs_forward: bool,
    needs_shadow: bool,
    asset: String,
    part: usize,
    verts: u64,
    indices: u32,
}

/// Índices de entrada agrupados por clave, en orden de primera aparición y
/// conservando el orden de entrada dentro de cada grupo. Devuelve posiciones
/// dentro de `keys`; el llamador las mapea a sus piezas.
fn group_by_key<K: Eq + Clone + std::hash::Hash>(keys: &[K]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slots: std::collections::HashMap<K, usize> = std::collections::HashMap::new();
    for (index, key) in keys.iter().enumerate() {
        match slots.get(key) {
            Some(&slot) => groups[slot].push(index),
            None => {
                slots.insert(key.clone(), groups.len());
                groups.push(vec![index]);
            }
        }
    }
    groups
}

impl State {
    /// Reconfigura el swapchain de Ash al nuevo tamaño del viewport.
    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        // The swapchain is recreated even at the same size (the
        // `Reconfigure` recovery path calls this with the current size);
        // only the HUD shape sync is skipped when nothing changed.
        let size_changed = self.size != new_size;
        self.size = new_size;
        if let Err(e) = self.vulkan.resize(new_size.width, new_size.height) {
            log::warn!(
                "[resize] no se pudo reconfigurar el swapchain: {}",
                first_line(&e.message)
            );
        }
        // The render-time Y transform (NDC buffer and egui pass) reads
        // the new size, so a live rebuild shows the preserved layout on
        // the very next frame.
        if size_changed && !self.player_ui_render_screen_layers().is_empty() {
            self.rebuild_player_ui_overlay_live();
        }
    }

    /// Fija el tamaño lógico del viewport sin tocar el swapchain.
    ///
    /// Lo usa el editor: el swapchain es de la ventana completa y la escena se dibuja
    /// en un sub-rectángulo, así que `State` solo necesita saber su tamaño.
    pub fn set_viewport_size(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 && self.size != new_size {
            self.size = new_size;
            // Embedded preview resized: same render-time transform.
            if !self.player_ui_render_screen_layers().is_empty() {
                self.rebuild_player_ui_overlay_live();
            }
        }
    }

    fn editor_selection_flag(
        &self,
        entity_id: crate::engine3d::ecs::EntityId,
        is_selected: bool,
        is_hovered: bool,
    ) -> f32 {
        if self.preview_playing {
            // Aura del tooltip (flag 8.0): tinte del color elegido + rim.
            return if self.interaction_highlight_target == Some(entity_id) {
                8.0
            } else {
                0.0
            };
        }
        if self.socket_bone_pick_entity == Some(entity_id) {
            return 0.0;
        }
        if self.bone_physics_pick_entity == Some(entity_id) {
            return 0.0;
        }
        // Preview de animación corriendo: sin aura de selección sobre esta
        // entidad para ver la animación limpia (vuelve sola al parar/fin).
        if self.entity_animation_play_state(entity_id).0 {
            return 0.0;
        }
        if is_selected {
            1.0
        } else if is_hovered {
            2.0
        } else {
            0.0
        }
    }

    /// Graba y presenta un frame entero (host standalone).
    pub fn render(&mut self) -> Result<(), SurfacePresentError> {
        let frame = {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("engine3d/begin_frame");
            match self.vulkan.begin_frame() {
                Ok(frame) => frame,
                Err(FrameAcquire::Outdated) => return Err(Reconfigure),
                Err(FrameAcquire::Skip) => {
                    #[cfg(feature = "profiling")]
                    puffin::profile_scope!("engine3d/frame_skipped");
                    return Err(SkipFrame);
                }
                Err(FrameAcquire::Fail(error)) => {
                    log::error!(
                        "no se pudo adquirir el frame: {}",
                        first_line(&error.message)
                    );
                    return Err(Validation);
                }
            }
        };
        self.render_into(&frame)?;
        self.finish_present(&frame);
        self.vulkan
            .submit_and_present(&frame)
            .map_err(|error| match error {
                FrameAcquire::Outdated | FrameAcquire::Skip => Reconfigure,
                FrameAcquire::Fail(error) => {
                    log::error!(
                        "no se pudo presentar el frame: {}",
                        first_line(&error.message)
                    );
                    Validation
                }
            })
    }

    /// Reparte el frustum en cascadas y calcula la matriz luz·proyección de cada capa.
    ///
    /// La base de cámara sale de la matriz de vista —válida tanto en órbita de editor como en
    /// FPS—: sus filas son right/up/backward en espacio mundo, y `forward = -backward`. El up de
    /// la luz es el que fija el cardinal del amanecer, no el de la cámara.
    fn build_shadow_cascades(&self, aspect: f32) -> CascadeFrame {
        let tier = self.shadow_tier;
        let count = tier.cascade_count().min(MAX_SHADOW_CASCADES);
        // Con Off no se dibuja nada, pero se calcula una cascada de relleno para que el array
        // contenga matrices finitas y `light_view_proj` siga siendo válido.
        let drawn = count.max(1);
        let map_size = self.active_shadow_map_size().max(1);
        let view = self.camera_view_matrix().to_cols_array_2d();
        let row = |index: usize| {
            GlamVec3::new(view[0][index], view[1][index], view[2][index]).normalize_or_zero()
        };
        let (right_cam, up_cam, backward) = (row(0), row(1), row(2));
        let (forward, right, up) = if backward == GlamVec3::ZERO
            || right_cam == GlamVec3::ZERO
            || up_cam == GlamVec3::ZERO
        {
            // Vista degenerada (ojo justo sobre el blanco): cámara canónica hacia -Z.
            (GlamVec3::NEG_Z, GlamVec3::X, GlamVec3::Y)
        } else {
            (-backward, right_cam, up_cam)
        };

        let near = self.camera.near.max(0.05);
        // Alcance = radio de bounds × escala del tier (x1.45 solo en Ultra), acotado al far
        // de la cámara: detrás de ahí no hay nada que sombrear.
        let radius = self.world_bounds_3d.radius().max(24.0);
        let far_limit = self.camera.far.max(near + 2.0);
        let shadow_far = (radius * tier.shadow_distance_scale()).clamp(near + 2.0, far_limit);
        let tan_half_fov_y = (self.camera.fov_y * 0.5).tan().max(1e-4);
        let eye = self.camera_world_position();
        let light_up = light_up_for_cardinal(self.sun_rise_cardinal);

        let set = cascade_set(
            &CascadeCamera {
                eye,
                forward,
                right,
                up,
                tan_half_fov_y,
                aspect: aspect.max(0.01),
                near,
                shadow_far,
            },
            drawn,
            map_size,
            self.directional_light_dir,
            light_up,
        );
        let mut out = CascadeFrame {
            matrices: set.matrices,
            splits: set.splits,
            extents: set.extents,
            params: [0.0; 4],
            count,
        };
        // Ninguna loncha encajó (sol degenerado / bounds inválidos): se mantiene la matriz
        // histórica sobre los bounds en vez de dejar identidades que proyectarían basura.
        if out.extents.iter().all(|extent| *extent == 0.0) {
            let fallback = self.build_light_view_proj();
            let fallback_extent = self.light_shadow_extent_m();
            out.matrices.fill(fallback);
            out.extents.fill(fallback_extent);
        }
        out.params = [
            tier.cascade_soft_radius(),
            tier.cascade_fade(),
            1.0 / map_size as f32,
            count as f32,
        ];
        out
    }

    /// Graba la escena en un `FrameTarget` abierto por otro host (el editor).
    ///
    /// Todos los datos de `FrameInput` se construyen como locales de este método, así que
    /// `frame` puede seguir prestado mientras `frame_renderer` se toma mutable.
    pub fn render_into(&mut self, frame: &FrameTarget) -> Result<(), SurfacePresentError> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/render");
        // Presupuesto de miniaturas: como mucho un poll o un render por frame.
        self.tick_model_thumbnail();
        self.update_animations();
        self.update_skinned_animations();
        self.sync_socket_attached_children();
        self.sync_player_ui_hud();

        let size = self.size;
        let aspect = size.width as f32 / size.height.max(1) as f32;
        // SSR y RTX son mutuamente excluyentes: el modo decide la cadena completa.
        let reflections = self.reflection_mode.is_active();
        let raytracing = self.reflection_mode == ReflectionMode::Rt;
        let ssr = self.reflection_mode == ReflectionMode::Ssr;

        // Gizmos siempre: si SSR/RT está apagado (default) la sonda no tiene malla
        // y sin wireframe el botón «Insertar sonda» parece no hacer nada.
        self.ensure_probe_slots_allocated();
        let probe_list = self.reflection_probe_render_list();
        let probe_fields = if reflections {
            self.reflection_probe_fields()
        } else {
            Vec::new()
        };
        let probes_active = reflections && self.reflection_probes_enabled && !probe_list.is_empty();

        // Uniformes de escena completos (cámara + luz + bias), como en el render wgpu.
        let view = self.camera_view_matrix();
        let eye = self.camera_world_position();
        let proj_stable = self.camera.proj_matrix(aspect);

        // Jitter Halton de TAA en NDC. La matriz estable se usa para velocity y para el
        // historial; solo `view_proj` (la que rasteriza) lleva el offset de subpíxel.
        let jitter_index = self.taa_frame;
        self.taa_frame = self.taa_frame.wrapping_add(1);
        let (jitter_x, jitter_y) = if self.taa_enabled && self.taa_jitter_scale > 0.0 {
            let scale = self.taa_jitter_scale.clamp(0.0, 2.0);
            let inv_w = 2.0 / size.width.max(1) as f32;
            let inv_h = 2.0 / size.height.max(1) as f32;
            (
                (halton(jitter_index + 1, 2) - 0.5) * inv_w * scale,
                (halton(jitter_index + 1, 3) - 0.5) * inv_h * scale,
            )
        } else {
            (0.0, 0.0)
        };
        let proj = Mat4::from_translation(GlamVec3::new(jitter_x, jitter_y, 0.0)) * proj_stable;
        let vp_stable = (proj_stable * view).to_cols_array_2d();
        let vp = proj * view;
        let view_proj = vp.to_cols_array_2d();
        let inv_view_proj = vp.inverse().to_cols_array_2d();
        let light_params = self.scene_light_params();
        let cascades = self.build_shadow_cascades(aspect);
        let probe_weight = if probes_active { PROBE_IBL_WEIGHT } else { 0.0 };
        // Primera persona: el fragment shader recorta la geometría dentro de
        // este radio alrededor del ojo (w = 0 en editor => recorte desactivado).
        let camera_clip_radius = if self.uses_player_fps_viewport() {
            self.play_camera_clip_radius
        } else {
            0.0
        };
        let scene_uni = SceneUniforms {
            view_proj,
            view_proj_stable: vp_stable,
            prev_view_proj: self.prev_view_proj,
            inv_view_proj,
            cam_pos: [eye.x, eye.y, eye.z, camera_clip_radius],
            light_dir: self.scene_light_dir(),
            light_color: self.scene_light_color(),
            // Histórico: el pase de sombras proyecta contra la ranura 0. La matriz de la
            // cascada 0 se rellena arriba junto con el array completo; no se parchea el UBO.
            light_view_proj: cascades.matrices[0],
            light_params,
            jitter: [
                jitter_x,
                jitter_y,
                probe_weight,
                self.shadow_world_texel_m(),
            ],
            depth_plane: [
                self.camera.near,
                self.camera.far,
                // Modo de reflejos: 0 = Off, 1 = SSR, 2 = RT. RT sigue siendo "activo" con
                // >= 0.5 (igual que antes); SSR se distingue con ~= 1.0 para que el forward
                // recupere spec directo y sondas como fallback sin tocar el camino RT.
                if raytracing {
                    2.0
                } else if ssr {
                    1.0
                } else {
                    0.0
                },
                // La capa de Grass va en el uniforme: `tex_layer_pad.w` también es el IOR
                // y, si queda en 0, el shader lee el checker del editor.
                self.worldgen.material_base.unwrap_or(0) as f32,
            ],
            shadow_bias: self.scene_shadow_bias(),
            aura_color: {
                let [r, g, b] = self.interaction_highlight_color;
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 0.0]
            },
            cascade_view_proj: cascades.matrices,
            cascade_splits: cascades.splits,
            cascade_extent: cascades.extents,
            cascade_params: cascades.params,
        };
        self.prev_view_proj = vp_stable;
        let scene_bytes = bytemuck::bytes_of(&scene_uni);

        // ── Partículas GPU-driven (F1: fuego) ────────────────────────────────────
        // Cada lote avanza el `sim_step` propio del emisor (precisión 1 del plan), así
        // que solo se construyen cuando este frame realmente va a simular. La base de
        // cámara sale de la matriz de vista (V es ortonormal: sus filas 0/1 son right/up
        // de cámara en mundo).
        let view_t = view.transpose();
        let particle_camera = crate::engine3d::vulkan::ParticleCamera {
            view_proj,
            cam_right: [view_t.x_axis.x, view_t.x_axis.y, view_t.x_axis.z, 0.0],
            cam_up: [view_t.y_axis.x, view_t.y_axis.y, view_t.y_axis.z, 0.0],
            near_far: [self.camera.near, self.camera.far],
        };
        self.sync_sun_particles();
        let particle_batches: Vec<crate::engine3d::vulkan::ParticleBatch> = self
            .particles
            .batches(self.delta_time, [eye.x, eye.y, eye.z])
            .into_iter()
            .map(|batch| crate::engine3d::vulkan::ParticleBatch {
                id: batch.id,
                max_particles: batch.max_particles,
                spawn: batch.spawn,
                reset: batch.reset,
                next_spawn: batch.next_spawn,
                dt: batch.dt,
                seed: batch.seed,
                read_is_a: batch.read_is_a,
                blend_alpha: batch.blend_alpha,
                wboit: batch.wboit,
                soft: batch.soft,
                softness: batch.softness,
                params: batch.params,
            })
            .collect();

        // ── Datos del frame (locales) ────────────────────────────────────────────
        let frustum_vp = {
            let raw = self
                .camera_to_uniform_at_anchor(self.orbit_view_anchor(), aspect)
                .view_proj;
            Mat4::from_cols_array_2d(&raw)
        };
        // Un caster fuera de pantalla puede proyectar sombra dentro de la vista si
        // está aguas arriba del sol. Ampliamos su AABB por la dirección de luz y
        // conservamos esas entidades solo para el shadow map (ver `forward_ids`).
        let caster_margin = self.shadow_caster_margin_m();
        let light_dir = self.directional_light_dir;

        let staged: Vec<StagedEntity> = self
            .world
            .query2::<crate::engine3d::ecs::MeshComponent, crate::engine3d::ecs::Transform>()
            .filter_map(|(id, mc, t)| {
                if self.model_animation_bindings.contains_key(&id) {
                    return None;
                }
                // Los fantasmas de colocación los dibuja su overlay translúcido: si
                // entraran aquí saldrían también opacos (sólido + semitransparente).
                if self.quick_build_ghost_id == Some(id) || self.plane_tool_ghost_id == Some(id) {
                    return None;
                }
                let is_ground = self
                    .world
                    .get::<crate::engine3d::ecs::NameComponent>(id)
                    .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
                let (mesh_center, mesh_half) = if is_ground {
                    (t.position, t.scale.abs() * 0.5)
                } else {
                    self.entity_world_pick_aabb(id, t)
                };
                if !is_ground
                    && !self
                        .world_bounds_3d
                        .intersects_world_aabb(mesh_center, mesh_half)
                {
                    return None;
                }
                let strict = is_ground || is_aabb_visible_3d(&frustum_vp, mesh_center, mesh_half);
                let caster = is_ground
                    || is_shadow_caster_visible(
                        &frustum_vp,
                        mesh_center,
                        mesh_half,
                        light_dir,
                        caster_margin,
                    );
                if !strict && !caster {
                    return None;
                }
                // LOD por distancia: solo entidades con variantes registradas
                // (`mesh_lod_variants`); el culling usa el AABB LOD0 sin cambios.
                let mut mesh_idx = mc.mesh_idx;
                if self.model_lod_enabled {
                    let level = crate::engine3d::config_3d::model_lod::select_lod_level(
                        mesh_center.distance(eye),
                        self.model_lod1_distance_m,
                        self.model_lod2_distance_m,
                    );
                    if level > 0
                        && let Some(lod_idx) = self.lod_mesh_idx_for(mc.mesh_idx, level)
                    {
                        mesh_idx = lod_idx;
                    }
                }
                Some(((id, mesh_idx, mc.tex_idx, t.to_matrix(), 0), strict))
            })
            .collect();

        let mut entities = Vec::with_capacity(staged.len());
        let mut forward_ids: HashSet<crate::engine3d::ecs::EntityId> =
            HashSet::with_capacity(staged.len());
        for (entry, strict) in staged {
            if strict {
                forward_ids.insert(entry.0);
            }
            entities.push(entry);
        }
        entities.sort_by_key(|a| a.4);

        // Los lotes se construyen una sola vez con el conjunto ampliado. La
        // partición deja el forward como prefijo del vec de casters.
        let mut batches = build_scene_instance_batches(self, &entities, &probe_fields);
        append_static_model_part_batches(self, &entities, &probe_fields, &mut batches);
        let partitioned = partition_scene_batches(batches, &forward_ids, |id| {
            entity_skips_shadow_cast(self, id)
        });

        // ── Probes: ranuras estables + catch-up / round-robin (una sonda por frame) ──
        let probe_captures: Vec<crate::engine3d::vulkan::ProbeCapture> = if probes_active {
            let ids: Vec<crate::engine3d::ecs::EntityId> =
                probe_list.iter().map(|(id, _, _)| *id).collect();
            self.sync_probe_capture_burst_for_entity_set(&ids);
            let burst = self.probe_capture_burst_all;
            self.probe_capture_burst_all = false;
            match crate::engine3d::probe_registry::next_probe_capture(
                burst,
                probe_list.len(),
                &mut self.probe_capture_cursor,
                &mut self.probe_capture_cooldown,
                &mut self.probe_capture_catchup,
            ) {
                Some(index) => {
                    let (_, position, slot) = probe_list[index];
                    vec![crate::engine3d::vulkan::ProbeCapture {
                        origin: position.to_array(),
                        slot,
                    }]
                }
                None => Vec::new(),
            }
        } else {
            self.probe_capture_catchup = 0;
            Vec::new()
        };

        // Geometría skinned trazable: se re-deforma cada pocos frames (ver
        // `SKINNED_TRACE_REFRESH_FRAMES`) porque rehacer el BVH en cada frame con un personaje
        // animado cuesta más de lo que un reflejo puede notar. El TLAS reutiliza esas mismas poses,
        // así que BVH y hardware ven exactamente la misma silueta.
        //
        // Va aquí, antes de enlazar `self.meshes`/texturas en los lotes: este paso crea y escribe
        // buffers GPU (necesita `&mut self`) y a partir de `static_batches` el `State` está
        // prestado hasta el final del frame.
        self.rt_skinned_tick = self.rt_skinned_tick.wrapping_add(1);
        self.rt_skinned_rebuild = false;
        if raytracing {
            let refresh_now = self
                .rt_skinned_tick
                .is_multiple_of(SKINNED_TRACE_REFRESH_FRAMES)
                || (self.vulkan.hw_rt() && self.rt_skinned_materials.is_empty())
                || (!self.vulkan.hw_rt() && self.rt_skinned_triangles.is_empty());
            if refresh_now {
                let targets = collect_skinned_trace_targets(self, &frustum_vp, &probe_fields);
                if self.vulkan.hw_rt() {
                    // HW RT usa el BLAS de posiciones poseadas; no deforma triángulos para el BVH.
                    self.rt_skinned_triangles.clear();
                    self.rt_skinned_materials = skinned_trace_materials(self, &targets);
                } else {
                    let (triangles, materials) = build_skinned_trace(self, &targets);
                    self.rt_skinned_triangles = triangles;
                    self.rt_skinned_materials = materials;
                }
                let rebuilt = refresh_skinned_rt_geometry(self, &targets);
                self.rt_skinned_rebuild = rebuilt;
            }
        } else {
            self.rt_skinned_triangles.clear();
            self.rt_skinned_materials.clear();
            self.rt_skinned_instances.clear();
        }

        let mut static_batches: Vec<MeshBatch> = Vec::new();
        let mut shadow_static_batches: Vec<MeshBatch> = Vec::new();
        for b in &partitioned.opaque {
            let Some(mesh) = self.meshes.get(b.mesh_idx) else {
                continue;
            };
            if b.forward_count > 0 {
                let instances = &b.instances[..b.forward_count];
                static_batches.push(MeshBatch {
                    vertex: &mesh.vertex_buffer,
                    index: &mesh.index_buffer,
                    index_count: mesh.index_count,
                    instances: bytemuck::cast_slice(instances),
                    instance_count: instances.len() as u32,
                    albedo: b.albedo,
                });
            }
            shadow_static_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: bytemuck::cast_slice(&b.instances),
                instance_count: b.instances.len() as u32,
                albedo: b.albedo,
            });
        }
        for b in &partitioned.opaque_no_shadow {
            let Some(mesh) = self.meshes.get(b.mesh_idx) else {
                continue;
            };
            static_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: bytemuck::cast_slice(&b.instances),
                instance_count: b.instances.len() as u32,
                albedo: b.albedo,
            });
        }
        let mut static_transparent_batches: Vec<MeshBatch> = Vec::new();
        for b in &partitioned.transparent {
            let Some(mesh) = self.meshes.get(b.mesh_idx) else {
                continue;
            };
            let instances_bytes = bytemuck::cast_slice(&b.instances);
            static_transparent_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: instances_bytes,
                instance_count: b.instances.len() as u32,
                albedo: b.albedo,
            });
        }
        // Fantasma de colocación (quick build / plano): entra por el pase blend.
        // Los instancias deben vivir hasta que se consuman los lotes.
        let ghost_instances = self.build_tool_ghost_overlay();
        for (mesh_idx, ghost, albedo) in &ghost_instances {
            let Some(mesh) = self.meshes.get(*mesh_idx) else {
                continue;
            };
            static_transparent_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: bytemuck::cast_slice(std::slice::from_ref(ghost)),
                instance_count: 1,
                albedo: *albedo,
            });
        }

        // ── Instancias skinned (modelos animados por joints) ──
        // Se recolectan las piezas visibles y se agrupan DESPUÉS: las del
        // mismo activo/pieza/geometría comparten draw (una instancia por
        // personaje, cada una con su paleta parcheada por `prepare_uploads`).
        // El pase transparente NO se agrupa: el orden entre draws afecta al
        // blend y se conserva el orden de recolección pieza a pieza.
        let mut pieces: Vec<SkinnedPiece> = Vec::new();
        for (&id, binding) in &self.model_animation_bindings {
            let Some(transform) = self.world.get::<crate::engine3d::ecs::Transform>(id) else {
                continue;
            };
            if self.sun_entity == Some(id) || self.quick_build_ghost_id == Some(id) {
                continue;
            }
            let is_ground = self
                .world
                .get::<crate::engine3d::ecs::NameComponent>(id)
                .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
            let (mesh_center, mesh_half) = if is_ground {
                (transform.position, transform.scale.abs() * 0.5)
            } else {
                self.entity_world_pick_aabb(id, transform)
            };
            if !is_ground
                && !self
                    .world_bounds_3d
                    .intersects_world_aabb(mesh_center, mesh_half)
            {
                continue;
            }
            let strict = is_ground || is_aabb_visible_3d(&frustum_vp, mesh_center, mesh_half);
            let caster = is_ground
                || is_shadow_caster_visible(
                    &frustum_vp,
                    mesh_center,
                    mesh_half,
                    light_dir,
                    caster_margin,
                );
            if !strict && !caster {
                continue;
            }
            let casts_shadow = caster && !entity_skips_shadow_cast(self, id);
            let is_selected =
                self.selected_entity == Some(id) || self.selected_entities.contains(&id);
            let is_hovered = self.hovered_entity == Some(id);
            let flag = self.editor_selection_flag(id, is_selected, is_hovered);
            for (part, &gpu_idx) in binding.part_gpu_indices.iter().enumerate() {
                let layer = binding
                    .part_tex_layers
                    .get(part)
                    .copied()
                    .unwrap_or(binding.tex_layer);
                // El número de capa se repite entre el array estándar y los de
                // bloques: resolverlo por búsqueda en `tex_layers` daría el primer
                // índice (legacy) y enlazaría el set equivocado. Cada pieza trae su
                // capa marcada: la marca decide el descriptor set por pieza.
                let albedo = crate::engine3d::texture::AlbedoArray::from_layer(layer);
                let mut inst =
                    crate::engine3d::mesh::InstanceData::new(transform.to_matrix(), flag, layer);
                // Cada material map puede vivir en el array estándar o en el de modelos
                // (independiente del albedo): la capa viaja marcada y el shader elige set.
                let map_layer = |v: Option<&u32>| -> f32 {
                    match v.copied() {
                        Some(u32::MAX) | None => -1.0,
                        Some(l) => crate::engine3d::mesh::material_map_layer_f32(l),
                    }
                };
                inst.material_maps[0] = map_layer(binding.part_mr_tex_layers.get(part));
                inst.material_maps[1] = map_layer(binding.part_ao_tex_layers.get(part));
                inst.material_maps[2] = map_layer(binding.part_emissive_tex_layers.get(part));
                inst.material_maps[3] = map_layer(binding.part_normal_tex_layers.get(part));
                if let Some(asset) = self.model_assets.get(&binding.asset_path)
                    && let Some(p) = asset.parts.get(part)
                {
                    inst.base_color_factor = p.base_color_factor;
                    inst.emissive_factor = [
                        p.emissive_factor[0],
                        p.emissive_factor[1],
                        p.emissive_factor[2],
                        p.normal_scale,
                    ];
                    crate::engine3d::mesh::apply_alpha_params(
                        &mut inst,
                        p.alpha_mode,
                        p.alpha_cutoff,
                    );
                }
                if let Some(pbr) = self.world.get::<SurfacePbr>(id) {
                    apply_surface_pbr_to_instance(&mut inst, pbr);
                }
                let skinned = crate::engine3d::mesh::SkinnedInstanceData::from_instance(&inst);
                // BLEND (glTF) siempre al lote transparente: en opaco el shader
                // descartaría sus texels con alfa < 0.98 (pelo de tarjetas).
                let transparent = inst.flag_pad[1] < 0.98 || inst.alpha_params[1] > 1.5;
                let needs_forward = strict;
                let needs_shadow = casts_shadow && !transparent;
                if needs_forward || needs_shadow {
                    // Sin entrada GPU no hay geometría que agrupar ni dibujar
                    // (antes la pieza se saltaba al construir el lote).
                    let Some(entry) = self.skinned_gpu_meshes.get(gpu_idx) else {
                        continue;
                    };
                    let Some(mesh) = entry.mesh.as_ref() else {
                        continue;
                    };
                    pieces.push(SkinnedPiece {
                        gpu_idx,
                        inst: skinned,
                        albedo,
                        transparent,
                        needs_forward,
                        needs_shadow,
                        asset: binding.asset_path.clone(),
                        part,
                        verts: mesh.vertex_buffer.size
                            / std::mem::size_of::<crate::engine3d::mesh::GpuSkinnedVertex>() as u64,
                        indices: mesh.index_count,
                    });
                }
            }
        }
        // Agrupar y volcar a arenas en dos fases: primero arenas + metadatos
        // (los `palettes` de cada lote apuntan a `palettes_store`, que ya no
        // muta al construir los lotes), después los `SkinnedBatch`. El
        // representante de cada grupo aporta VBO/IBO: bytes idénticos para
        // todo el grupo por construcción de la clave (activo+pieza+geometría).
        struct BatchMeta {
            rep: usize,
            offset: usize,
            len: usize,
            count: u32,
            albedo: crate::engine3d::texture::AlbedoArray,
            pal_slot: usize,
        }
        let mut skinned_arena: Vec<u8> = Vec::new();
        let mut shadow_arena: Vec<u8> = Vec::new();
        let mut palettes_store: Vec<Vec<&[[[f32; 4]; 4]]>> = Vec::new();
        let mut fwd_metas: Vec<BatchMeta> = Vec::new();
        let mut trans_metas: Vec<BatchMeta> = Vec::new();
        let mut shadow_metas: Vec<BatchMeta> = Vec::new();

        // Forward opaco instanciado: la clave incluye `albedo` porque el set
        // de albedo se enlaza por lote en `draw_forward`.
        let fwd_idxs: Vec<usize> = pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| p.needs_forward && !p.transparent)
            .map(|(i, _)| i)
            .collect();
        let fwd_keys: Vec<(&str, usize, crate::engine3d::texture::AlbedoArray, u64, u32)> =
            fwd_idxs
                .iter()
                .map(|&i| {
                    let p = &pieces[i];
                    (p.asset.as_str(), p.part, p.albedo, p.verts, p.indices)
                })
                .collect();
        for group in group_by_key(&fwd_keys) {
            let offset = skinned_arena.len();
            let mut pals = Vec::with_capacity(group.len());
            for &g in &group {
                let piece = &pieces[fwd_idxs[g]];
                skinned_arena.extend_from_slice(bytemuck::bytes_of(&piece.inst));
                pals.push(self.skinned_gpu_meshes[piece.gpu_idx].palette_slice());
            }
            let first = &pieces[fwd_idxs[group[0]]];
            palettes_store.push(pals);
            fwd_metas.push(BatchMeta {
                rep: first.gpu_idx,
                offset,
                len: skinned_arena.len() - offset,
                count: group.len() as u32,
                albedo: first.albedo,
                pal_slot: palettes_store.len() - 1,
            });
        }
        // Transparente: un lote unitario por pieza, en orden de recolección
        // (el blend entre personajes no debe reordenarse al agrupar).
        for piece in pieces.iter().filter(|p| p.needs_forward && p.transparent) {
            let offset = skinned_arena.len();
            skinned_arena.extend_from_slice(bytemuck::bytes_of(&piece.inst));
            palettes_store.push(vec![self.skinned_gpu_meshes[piece.gpu_idx].palette_slice()]);
            trans_metas.push(BatchMeta {
                rep: piece.gpu_idx,
                offset,
                len: skinned_arena.len() - offset,
                count: 1,
                albedo: piece.albedo,
                pal_slot: palettes_store.len() - 1,
            });
        }
        // Shadow instanciado: misma identidad de pieza que el forward pero
        // sin `albedo` en la clave (el pase de sombras enlaza el set vacío).
        // Arena propia: los grupos de shadow pueden diferir de los forward
        // (casters fuera de cámara sin draw forward).
        let sh_idxs: Vec<usize> = pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| p.needs_shadow)
            .map(|(i, _)| i)
            .collect();
        let sh_keys: Vec<(&str, usize, u64, u32)> = sh_idxs
            .iter()
            .map(|&i| {
                let p = &pieces[i];
                (p.asset.as_str(), p.part, p.verts, p.indices)
            })
            .collect();
        for group in group_by_key(&sh_keys) {
            let offset = shadow_arena.len();
            let mut pals = Vec::with_capacity(group.len());
            for &g in &group {
                let piece = &pieces[sh_idxs[g]];
                shadow_arena.extend_from_slice(bytemuck::bytes_of(&piece.inst));
                pals.push(self.skinned_gpu_meshes[piece.gpu_idx].palette_slice());
            }
            let first = &pieces[sh_idxs[group[0]]];
            palettes_store.push(pals);
            shadow_metas.push(BatchMeta {
                rep: first.gpu_idx,
                offset,
                len: shadow_arena.len() - offset,
                count: group.len() as u32,
                albedo: first.albedo,
                pal_slot: palettes_store.len() - 1,
            });
        }

        let mut skinned_batches: Vec<SkinnedBatch> = Vec::new();
        for meta in &fwd_metas {
            let Some(entry) = self.skinned_gpu_meshes.get(meta.rep) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            skinned_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: &skinned_arena[meta.offset..meta.offset + meta.len],
                instance_count: meta.count,
                palettes: &palettes_store[meta.pal_slot],
                albedo: meta.albedo,
            });
        }
        let mut skinned_transparent_batches: Vec<SkinnedBatch> = Vec::new();
        for meta in &trans_metas {
            let Some(entry) = self.skinned_gpu_meshes.get(meta.rep) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            skinned_transparent_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: &skinned_arena[meta.offset..meta.offset + meta.len],
                instance_count: meta.count,
                palettes: &palettes_store[meta.pal_slot],
                albedo: meta.albedo,
            });
        }
        let mut shadow_skinned_batches: Vec<SkinnedBatch> = Vec::new();
        for meta in &shadow_metas {
            let Some(entry) = self.skinned_gpu_meshes.get(meta.rep) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            shadow_skinned_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: &shadow_arena[meta.offset..meta.offset + meta.len],
                instance_count: meta.count,
                palettes: &palettes_store[meta.pal_slot],
                albedo: meta.albedo,
            });
        }

        // ── Overlays gizmo (paridad con `grid_pipeline`/`gizmo_pipeline` de wgpu) ──
        let gizmo_vp = self
            .camera_to_uniform_at_anchor(self.orbit_view_anchor(), aspect)
            .view_proj;
        let world_uni_bytes =
            bytemuck::cast_slice(&crate::engine3d::gizmo::gizmo_uniform_world(gizmo_vp)).to_vec();
        let identity_uni_bytes =
            bytemuck::cast_slice(&crate::engine3d::gizmo::GIZMO_UNIFORM_IDENTITY).to_vec();

        let mut gizmos: Vec<crate::engine3d::vulkan::GizmoBatch> = Vec::new();

        if self.debug_mode && !self.preview_playing {
            let key =
                crate::engine3d::config_3d::collision_overlay::editor_collision_overlay_key(self);
            if self.collision_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::collision_overlay::editor_collision_overlay_verts(
                        self,
                    );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.collision_overlay_buffer,
                    &verts,
                );
                self.collision_overlay_buffer.content_hash = key;
            }
            if self.collision_overlay_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.collision_overlay_buffer.vertex_buffer,
                    vertex_count: self.collision_overlay_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
            }
        }

        if !self.preview_playing || self.debug_mode {
            crate::engine3d::gizmo::refresh_lines(
                &self.vulkan,
                &mut self.probe_gizmo_buffer,
                probe_gizmo_key(&probe_list),
                || build_probe_gizmo_verts(&probe_list),
            );
            if self.probe_gizmo_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.probe_gizmo_buffer.vertex_buffer,
                    vertex_count: self.probe_gizmo_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
            }
        }

        // Gizmo de cámara FP en modo editor: cubito en el ojo + frustum hasta el
        // rectángulo lejano, para visualizar a dónde mirará la cámara al pulsar Play.
        if !self.preview_playing
            && !self.player_ui_edit_active
            && self.has_play_character()
            && let Some((eye, yaw, pitch)) = self.play_character_camera_gizmo_pose()
        {
            let fov_y = self.camera.fov_y;
            let distance = self.fps_editor_frustum_distance;
            let key = fps_frustum_key(eye, yaw, pitch, fov_y, aspect, distance);
            if self.fps_frustum_buffer.content_hash != key {
                let verts = crate::engine3d::gizmo::fps_camera_frustum_verts(
                    eye, yaw, pitch, fov_y, aspect, distance,
                );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.fps_frustum_buffer,
                    &verts,
                );
                self.fps_frustum_buffer.content_hash = key;
            }
            if self.fps_frustum_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.fps_frustum_buffer.vertex_buffer,
                    vertex_count: self.fps_frustum_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
            }
        }

        if !self.preview_playing && !self.player_ui_edit_active {
            let key =
                crate::engine3d::config_3d::skeleton_debug::selected_skeleton_overlay_key(self);
            if self.skeleton_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::skeleton_debug::selected_skeleton_overlay_verts(
                        self,
                    );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.skeleton_overlay_buffer,
                    &verts,
                );
                self.skeleton_overlay_buffer.content_hash = key;
            }
            if self.skeleton_overlay_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.skeleton_overlay_buffer.vertex_buffer,
                    vertex_count: self.skeleton_overlay_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
            }
            let key = crate::engine3d::config_3d::socket_debug::selected_socket_overlay_key(self);
            if self.socket_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::socket_debug::selected_socket_overlay_verts(self);
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.socket_overlay_buffer,
                    &verts,
                );
                self.socket_overlay_buffer.content_hash = key;
            }
            if self.socket_overlay_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.socket_overlay_buffer.vertex_buffer,
                    vertex_count: self.socket_overlay_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
            }
        }

        if (!self.preview_playing || self.debug_mode) && self.world_bounds_buffer.vertex_count > 0 {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.world_bounds_buffer.vertex_buffer,
                vertex_count: self.world_bounds_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: true,
            });
        }

        // Círculos de los emisores (siempre en edición y en play con debug;
        // sin círculo en play normal) y disco de hover del sol: relleno
        // translúcido azul, igual que el resaltado de modelos 3D.
        if (!self.preview_playing || self.debug_mode) && !self.player_ui_edit_active {
            let key = self.hover_highlight_overlay_key();
            if self.emitter_hover_overlay.content_hash != key {
                let verts = self.hover_highlight_overlay_verts();
                crate::engine3d::gizmo::write_triangles(
                    &self.vulkan,
                    &mut self.emitter_hover_overlay,
                    &verts,
                );
                self.emitter_hover_overlay.content_hash = key;
            }
            if self.emitter_hover_overlay.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.emitter_hover_overlay.vertex_buffer,
                    vertex_count: self.emitter_hover_overlay.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: false,
                });
            }
        }

        // Widget de transformación (traslación/rotación).
        let transform_uniform_bytes;
        if !self.preview_playing
            && !self.player_ui_edit_active
            && self.socket_bone_pick_entity.is_none()
            && self.bone_physics_pick_entity.is_none()
            && self.pivot_edit_mode.is_none()
            && let Some(origin) = self.selection_center()
        {
            let (gizmo_scale, axis_start) = match self.transform_gizmo_mode {
                crate::engine3d::config_3d::transform_gizmo::TransformGizmoMode::Translate => (
                    self.transform_gizmo_world_scale().unwrap_or(1.0),
                    self.transform_gizmo_axis_start_mesh()
                        .unwrap_or([0.0, 0.0, 0.0]),
                ),
                crate::engine3d::config_3d::transform_gizmo::TransformGizmoMode::Rotate => (
                    self.transform_gizmo_rotation_world_scale().unwrap_or(1.0),
                    [0.0, 0.0, 0.0],
                ),
            };
            let model =
                Mat4::from_translation(origin) * Mat4::from_scale(GlamVec3::splat(gizmo_scale));
            let hovered = self.hovered_gizmo_axis.map(|a| a as f32).unwrap_or(-1.0);
            let active = self.active_gizmo_axis.map(|a| a as f32).unwrap_or(-1.0);
            let uniform = crate::engine3d::gizmo::gizmo_uniform(
                gizmo_vp,
                model.to_cols_array_2d(),
                hovered,
                active,
                axis_start,
            );
            transform_uniform_bytes = bytemuck::cast_slice(&uniform).to_vec();
            let buffer = match self.transform_gizmo_mode {
                crate::engine3d::config_3d::transform_gizmo::TransformGizmoMode::Translate => {
                    &self.gizmo_buffer
                }
                crate::engine3d::config_3d::transform_gizmo::TransformGizmoMode::Rotate => {
                    &self.gizmo_rotate_buffer
                }
            };
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &buffer.vertex_buffer,
                vertex_count: buffer.vertex_count,
                uniform: &transform_uniform_bytes,
                lines: false,
            });
        }

        // Terraform footprint preview: filled rings plus outline ribbon,
        // rebuilt on cursor moves into `tool_overlay_buffer`. It was built
        // but never batched here, so the tool showed no gizmo at all.
        if !self.preview_playing
            && self.terraform_is_active()
            && self.tool_overlay_buffer.vertex_count > 0
        {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.tool_overlay_buffer.vertex_buffer,
                vertex_count: self.tool_overlay_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: self.tool_overlay_buffer.lines,
            });
        }

        // Overlays 2D del editor de Player UI (identidad, espacio NDC).
        if self.player_ui_edit_active {
            if self.ui_work_grid_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.ui_work_grid_buffer.vertex_buffer,
                    vertex_count: self.ui_work_grid_buffer.vertex_count,
                    uniform: &identity_uni_bytes,
                    lines: true,
                });
            }
            if self.player_ui_object_draw_overlay.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.player_ui_object_draw_overlay.vertex_buffer,
                    vertex_count: self.player_ui_object_draw_overlay.vertex_count,
                    uniform: &identity_uni_bytes,
                    lines: false,
                });
            }
        }
        if self.player_ui_hud_visible() {
            if self.player_ui_text_overlay_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.player_ui_text_overlay_buffer.vertex_buffer,
                    vertex_count: self.player_ui_text_overlay_buffer.vertex_count,
                    uniform: &identity_uni_bytes,
                    lines: false,
                });
            }
            if self.player_ui_text_editing_id.is_some()
                && self.player_ui_caret_blink_visible()
                && self.player_ui_caret_buffer.vertex_count > 0
            {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.player_ui_caret_buffer.vertex_buffer,
                    vertex_count: self.player_ui_caret_buffer.vertex_count,
                    uniform: &identity_uni_bytes,
                    lines: false,
                });
            }
        }

        // Anillo de progreso de la interacción «mantener» (NDC, detrás del botón HUD).
        if self.preview_playing && self.interaction_ring_buffer.vertex_count > 0 {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.interaction_ring_buffer.vertex_buffer,
                vertex_count: self.interaction_ring_buffer.vertex_count,
                uniform: &identity_uni_bytes,
                lines: false,
            });
        }

        let prompt_glyphs = &self.interaction_prompt_glyph_instances;
        let hud_ready = !self.player_ui_glyph_instances.is_empty() || !prompt_glyphs.is_empty();
        let mut hud_scratch = Vec::new();
        let hud_instances: &[u8] = if prompt_glyphs.is_empty() {
            bytemuck::cast_slice(&self.player_ui_glyph_instances)
        } else {
            hud_scratch.reserve(self.player_ui_glyph_instances.len() + prompt_glyphs.len());
            hud_scratch.extend_from_slice(&self.player_ui_glyph_instances);
            hud_scratch.extend_from_slice(prompt_glyphs);
            bytemuck::cast_slice(&hud_scratch)
        };
        let hud_instance_count = if prompt_glyphs.is_empty() {
            self.player_ui_glyph_instances.len() as u32
        } else {
            hud_scratch.len() as u32
        };
        let hud_vertex = hud_ready.then_some(&self.hud_quad_mesh.vertex_buffer);
        let hud_index = hud_ready.then_some(&self.hud_quad_mesh.index_buffer);
        let hud_index_count = if hud_ready {
            self.hud_quad_mesh.index_count
        } else {
            0
        };
        let hud_atlas = if hud_ready {
            Some(self.player_ui_text_atlas.image())
        } else {
            None
        };

        let rt_records = if raytracing {
            collect_rt_instances(self, &partitioned.opaque, &partitioned.opaque_no_shadow)
        } else {
            Vec::new()
        };
        // Con RT por hardware el TLAS ya tiene las instancias: no hace falta deformar
        // todos los triángulos ni reconstruir el BVH software cada vez que algo se mueve.
        let hw_rt = raytracing && self.vulkan.hw_rt();
        let packed_materials: Vec<RtMaterialGpu> = if hw_rt {
            self.rt_scene_cache = None;
            pack_rt_materials(self, &rt_records)
        } else {
            Vec::new()
        };
        let rt_blob: Option<Arc<RtSceneBlob>> = if raytracing && !hw_rt {
            let hash = rt_scene_hash(self, &rt_records);
            let cached = self
                .rt_scene_cache
                .as_ref()
                .and_then(|(cached_hash, blob)| (*cached_hash == hash).then(|| Arc::clone(blob)));
            match cached {
                Some(blob) => Some(blob),
                None => {
                    let blob = Arc::new(build_rt_scene(self, &rt_records));
                    self.rt_scene_cache = Some((hash, Arc::clone(&blob)));
                    Some(blob)
                }
            }
        } else if !raytracing {
            self.rt_scene_cache = None;
            None
        } else {
            None
        };

        let mut rt: Vec<RtBatch> = Vec::with_capacity(rt_records.len());
        for (index, rec) in rt_records.iter().enumerate() {
            let Some(mesh) = self.meshes.get(rec.mesh_idx) else {
                continue;
            };
            rt.push(RtBatch {
                key: rec.mesh_idx as u64,
                vertex: &mesh.vertex_buffer,
                index: mesh.rt_index_buffer(),
                vertex_stride: rt_blas_vertex_stride(),
                vertex_count: mesh.rt_positions.len() as u32,
                index_count: mesh.rt_index_count(),
                transform: mat4_to_tlas_transform(rec.transform),
                rebuild: false,
                material_slot: index,
            });
        }
        // Reflejos trazados por hardware para lo skinned: mismas poses que ya calculó el
        // refresco del BVH, con su propio BLAS (UPDATE en el command buffer del frame que
        // cambió la pose, sin submit ni fence extra).
        // La clave no colisiona con `mesh_idx` de los lotes estáticos por el bit alto.
        let skinned_base = rt_records.len();
        for instance in &self.rt_skinned_instances {
            let Some(entry) = self.skinned_gpu_meshes.get(instance.gpu_mesh_idx) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            let Some(buffer) = self.rt_skinned_vertices.get(&instance.gpu_mesh_idx) else {
                continue;
            };
            if instance.vertex_count == 0
                || mesh.index_count < 3
                || buffer.size < u64::from(instance.vertex_count) * 12
            {
                continue;
            }
            rt.push(RtBatch {
                key: (instance.gpu_mesh_idx as u64) | (1 << 63),
                vertex: buffer,
                index: &mesh.index_buffer,
                vertex_stride: 12,
                vertex_count: instance.vertex_count,
                index_count: mesh.index_count,
                transform: instance.transform,
                rebuild: self.rt_skinned_rebuild,
                material_slot: skinned_base + instance.material_slot as usize,
            });
        }

        let empty: &[u8] = &[];
        let packed_material_bytes: &[u8] = bytemuck::cast_slice(&packed_materials);
        let (bvh_nodes, bvh_node_count, bvh_tris, bvh_tri_count, materials, material_count) =
            match rt_blob.as_ref() {
                Some(blob) => (
                    blob.nodes.as_slice(),
                    blob.node_count,
                    blob.tris.as_slice(),
                    blob.tri_count,
                    blob.materials.as_slice(),
                    blob.material_count,
                ),
                None if hw_rt => (
                    empty,
                    0,
                    empty,
                    0,
                    packed_material_bytes,
                    packed_materials.len() as u32,
                ),
                None => (empty, 0, empty, 0, empty, 0),
            };

        let albedo = self.texture_array.image();
        let model_albedo = self.model_texture_array.as_ref().map(|array| array.image());
        let normal_maps = self
            .normal_texture_array
            .as_ref()
            .map(|array| array.image());
        let mid_model_albedo = self
            .mid_model_texture_array
            .as_ref()
            .map(|array| array.image());
        let mid_normal_maps = self
            .mid_normal_texture_array
            .as_ref()
            .map(|array| array.image());

        let input = crate::engine3d::vulkan::FrameInput {
            scene: scene_bytes,
            sky: self.sky_uniform_for_frame(),
            sun_above_horizon: self.sun_above_horizon(),
            shadows: self.shadow_tier != ShadowTier::Off,
            shadow_map_size: self.active_shadow_map_size(),
            shadow_cascades: cascades.count,
            msaa_samples: self.msaa_sample_count,
            ssaa_scale: self.ssaa_scale,
            debug_ssr_view: self.reflection_debug_view == ReflectionDebugView::SsrDebug,
            debug_rt_view: self.reflection_debug_view == ReflectionDebugView::RtDebug,
            taa_enabled: self.taa_enabled,
            taa_blend: self.taa_blend,
            camera_filters: self.camera_filters,
            reflections,
            ssr,
            raytracing,
            rtx: self.rtx_preset(),
            ssr_preset: self.ssr_preset(),
            probe_captures: &probe_captures,
            static_batches: &static_batches,
            shadow_static_batches: &shadow_static_batches,
            static_transparent_batches: &static_transparent_batches,
            skinned_batches: &skinned_batches,
            shadow_skinned_batches: &shadow_skinned_batches,
            skinned_transparent_batches: &skinned_transparent_batches,
            gizmos: &gizmos,
            hud_vertex,
            hud_index,
            hud_index_count,
            hud_instances,
            hud_instance_count,
            hud_atlas,
            albedo,
            model_albedo,
            normal_maps,
            mid_model_albedo,
            mid_normal_maps,
            maps_in_mid: self.texture_source_cap() > crate::engine3d::texture::MID_TEXTURE_SIZE,
            rt: &rt,
            materials,
            material_count,
            bvh_nodes,
            bvh_node_count,
            bvh_tris,
            bvh_tri_count,
            particles: &particle_batches,
            particle_camera,
            volumetric_center: [eye.x, eye.y, eye.z],
            volumetric_light_dir: {
                let d = self.scene_light_dir();
                [d[0], d[1], d[2]]
            },
            volumetric_resolution: if self.shadow_tier.volumetric_enabled() {
                self.shadow_tier.volumetric_resolution()
            } else {
                0
            },
            volumetric_steps: self.shadow_tier.volumetric_steps(),
            volumetric_blend: self.shadow_tier.volumetric_blend(),
        };

        // `last_draw_calls` se inicializaba a 0 y nunca se actualizaba en 3D
        // (el 2D sí lo cuenta en `vulkan_render.rs`). Reflejamos los lotes que
        // este frame envía al renderer antes de grabarlo.
        self.last_draw_calls = count_frame_draws(&input);

        self.frame_renderer
            .as_mut()
            .expect("FrameRenderer no inicializado")
            .record(frame, &input)
            .map_err(|error| {
                log::error!("no se pudo grabar el frame: {}", first_line(&error.message));
                Validation
            })?;

        // HUD egui del juego (todos los tipos del Player UI): pase sobre la
        // escena en el mismo command buffer, antes de `finish_present` en
        // standalone o del pase egui del editor en embebido. Mismo camino
        // en ambos contextos: solo cambian el rect del `frame` y los
        // eventos ya traducidos que entrega el host.
        self.render_egui_hud(frame);
        Ok(())
    }

    /// Transita la imagen del swapchain a `PRESENT_SRC_KHR` tras grabar la escena.
    ///
    /// En ventana única el editor no la llama: graba egui encima y transita al final.
    pub fn finish_present(&self, frame: &FrameTarget) {
        if let Some(renderer) = self.frame_renderer.as_ref() {
            renderer.finish_present(frame);
        }
    }
}

fn probe_gizmo_key(list: &[(crate::engine3d::ecs::EntityId, GlamVec3, usize)]) -> u64 {
    let mut hash = crate::engine3d::gizmo::overlay_hash();
    crate::engine3d::gizmo::mix_u64(&mut hash, list.len() as u64);
    for (id, position, slot) in list {
        crate::engine3d::gizmo::mix_u64(&mut hash, u64::from(*id));
        crate::engine3d::gizmo::mix_vec3(&mut hash, position.to_array());
        crate::engine3d::gizmo::mix_u64(&mut hash, *slot as u64);
    }
    hash
}

fn fps_frustum_key(
    eye: GlamVec3,
    yaw: f32,
    pitch: f32,
    fov_y: f32,
    aspect: f32,
    distance: f32,
) -> u64 {
    let mut hash = crate::engine3d::gizmo::overlay_hash();
    crate::engine3d::gizmo::mix_vec3(&mut hash, eye.to_array());
    crate::engine3d::gizmo::mix_f32(&mut hash, yaw);
    crate::engine3d::gizmo::mix_f32(&mut hash, pitch);
    crate::engine3d::gizmo::mix_f32(&mut hash, fov_y);
    crate::engine3d::gizmo::mix_f32(&mut hash, aspect);
    crate::engine3d::gizmo::mix_f32(&mut hash, distance);
    hash
}

/// Draws aproximados del frame: un draw por lote de geometría visible, más
/// HUD y pase de sombras. El conteo exacto de `vkCmdDraw*` está repartido entre
/// los pases del `FrameRenderer`; para el overlay basta con reflejar la carga.
fn count_frame_draws(input: &crate::engine3d::vulkan::FrameInput<'_>) -> u32 {
    let mut calls = 0u32;
    calls += input.static_batches.len() as u32;
    calls += input.static_transparent_batches.len() as u32;
    calls += input.skinned_batches.len() as u32;
    calls += input.skinned_transparent_batches.len() as u32;
    calls += input.gizmos.len() as u32;
    calls += input.rt.len() as u32;
    calls += input.particles.len() as u32;
    if input.hud_index_count > 0 {
        calls += 1;
    }
    if input.shadows && input.sun_above_horizon {
        calls += input.shadow_static_batches.len() as u32;
        calls += input.shadow_skinned_batches.len() as u32;
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_by_key_groups_in_first_appearance_order() {
        // Dos personajes con la misma pieza (misma clave) comparten grupo;
        // una clave distinta (otra pieza o geometría) abre grupo nuevo. El
        // orden de entrada se conserva dentro de cada grupo.
        let keys = [
            ("hero", 0u32),
            ("hero", 1),
            ("hero", 0),
            ("villain", 0),
            ("hero", 0),
        ];
        assert_eq!(group_by_key(&keys), vec![vec![0, 2, 4], vec![1], vec![3]]);
    }

    #[test]
    fn tlas_transform_is_row_major_3x4() {
        let matrix = Mat4::from_translation(GlamVec3::new(1.0, 2.0, 3.0));
        assert_eq!(
            mat4_to_tlas_transform(matrix),
            [
                1.0, 0.0, 0.0, 1.0, //
                0.0, 1.0, 0.0, 2.0, //
                0.0, 0.0, 1.0, 3.0,
            ]
        );
    }

    /// El BLAS del RT y el pipeline de raster comparten el VBO estático: el paso
    /// que recibe el BLAS tiene que ser el tamaño de `GpuVertex` y el `stride` del
    /// binding 0 (24 B, literal en `pipelines::static_vertex()`, que a su vez tiene
    /// su propio test contra `size_of::<GpuVertex>()`). Si alguien cambia el layout
    /// y solo actualiza uno de los dos, el trazado lee posiciones desfasadas sin
    /// fallar la compilación.
    #[test]
    fn rt_blas_vertex_stride_matches_the_gpu_layout() {
        use crate::engine3d::mesh::GpuVertex;
        use std::mem::{offset_of, size_of};

        assert_eq!(
            rt_blas_vertex_stride(),
            size_of::<GpuVertex>() as u64,
            "el paso del BLAS debe ser el tamaño del vértice que sube a la GPU"
        );
        assert_eq!(
            rt_blas_vertex_stride(),
            24,
            "el paso del BLAS debe seguir al binding estático de `pipelines::static_vertex()`"
        );
        // El BLAS lee el vértice desde el inicio del struct: la posición va primero.
        assert_eq!(offset_of!(GpuVertex, position), 0);
    }

    fn test_view_proj() -> Mat4 {
        let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
        let view = Mat4::look_at_rh(GlamVec3::ZERO, GlamVec3::NEG_Z, GlamVec3::Y);
        proj * view
    }

    #[test]
    fn frustum_keeps_aabb_in_front() {
        let vp = test_view_proj();
        assert!(is_aabb_visible_3d(
            &vp,
            GlamVec3::new(0.0, 0.0, -5.0),
            GlamVec3::splat(0.5)
        ));
        assert!(is_aabb_visible_3d(
            &vp,
            GlamVec3::new(0.0, 0.0, -80.0),
            GlamVec3::splat(0.5)
        ));
    }

    #[test]
    fn frustum_culls_aabb_behind_camera() {
        let vp = test_view_proj();
        assert!(!is_aabb_visible_3d(
            &vp,
            GlamVec3::new(0.0, 0.0, 5.0),
            GlamVec3::splat(0.5)
        ));
    }

    #[test]
    fn frustum_culls_aabb_before_near_plane() {
        let vp = test_view_proj();
        assert!(!is_aabb_visible_3d(
            &vp,
            GlamVec3::new(0.0, 0.0, -0.01),
            GlamVec3::splat(0.001)
        ));
    }
}
