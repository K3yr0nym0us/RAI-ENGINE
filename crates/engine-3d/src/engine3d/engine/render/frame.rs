use super::*;
use crate::engine3d::config_3d::lod_transition::{fade_casts_shadow, fade_in_code, fade_out_code};
use crate::engine3d::engine::render::shadow_cull::{ShadowCulling, face_instance_runs};
use crate::engine3d::particles::light::{MAX_SHADOWED_POINT_LIGHTS, POINT_SHADOW_FACES};

/// Cierra el scope de puffin anterior y abre el siguiente tramo de
/// `render_into`; sin la feature `profiling` no genera código.
macro_rules! phase {
    ($guard:ident, $name:literal) => {
        #[cfg(feature = "profiling")]
        {
            drop($guard.take());
            $guard = puffin::profile_scope_custom!($name);
        }
    };
}

impl State {
    /// Graba la escena en un `FrameTarget` abierto por otro host (el editor).
    ///
    /// Todos los datos de `FrameInput` se construyen como locales de este m├®todo, as├¡ que
    /// `frame` puede seguir prestado mientras `frame_renderer` se toma mutable.
    pub fn render_into(&mut self, frame: &FrameTarget) -> Result<(), SurfacePresentError> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/render");
        #[cfg(feature = "profiling")]
        let mut phase: Option<puffin::ProfilerScope> = None;
        let snapshot = self.snapshot_mode;
        let capture = self.capture_frame;
        let side_effects = !snapshot && !capture;
        let ui_visible = !snapshot && (!capture || self.capture_include_ui);
        phase!(phase, "render/model_thumbnail");
        // Presupuesto de miniaturas: como mucho un poll o un render por frame.
        if side_effects {
            self.tick_model_thumbnail();
        }
        phase!(phase, "render/animations");
        if side_effects {
            self.update_animations();
            self.update_skinned_animations();
        }
        phase!(phase, "render/socket_children");
        self.sync_socket_attached_children();
        phase!(phase, "render/player_ui_hud_sync");
        if side_effects {
            self.sync_player_ui_hud();
        }

        phase!(phase, "render/probes_and_camera");
        let size = self.size;
        let aspect = size.width as f32 / size.height.max(1) as f32;
        // SSR y RTX son mutuamente excluyentes: el modo decide la cadena completa.
        let reflections = !snapshot && self.reflection_mode.is_active();
        let raytracing = !snapshot && self.reflection_mode == ReflectionMode::Rt;
        let ssr = !snapshot && self.reflection_mode == ReflectionMode::Ssr;

        // Gizmos siempre: si SSR/RT est├í apagado (default) la sonda no tiene malla
        // y sin wireframe el bot├│n ┬½Insertar sonda┬╗ parece no hacer nada.
        self.ensure_probe_slots_allocated();
        let probe_list = self.reflection_probe_render_list();
        let probe_fields = if reflections {
            self.reflection_probe_fields()
        } else {
            Vec::new()
        };
        let probes_active = reflections && self.reflection_probes_enabled && !probe_list.is_empty();

        // Uniformes de escena completos (cámara + luz + bias).
        let view = self.camera_view_matrix();
        let eye = self.camera_world_position();
        let proj_stable = self.camera_proj_matrix(aspect);
        let taa_enabled = !snapshot && !capture && self.taa_enabled;

        // Jitter Halton de TAA en NDC. La matriz estable se usa para velocity y para el
        // historial; solo `view_proj` (la que rasteriza) lleva el offset de subp├¡xel.
        let jitter_index = self.taa_frame;
        self.taa_frame = self.taa_frame.wrapping_add(1);
        let (jitter_x, jitter_y) = if taa_enabled && self.taa_jitter_scale > 0.0 {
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
        let mut light_params = self.scene_light_params();
        // z/w: distancias del desvanecido del relieve del terreno.
        [light_params[2], light_params[3]] =
            crate::engine3d::config_3d::worldgen::terrain_detail_fade(
                self.model_lod_enabled,
                self.model_lod1_distance_m,
                self.model_lod2_distance_m,
            );
        phase!(phase, "render/shadow_cascades");
        let cascades = self.build_shadow_cascades(aspect);
        phase!(phase, "render/scene_uniforms");
        let probe_weight = if probes_active { PROBE_IBL_WEIGHT } else { 0.0 };
        // Primera persona: el fragment shader recorta la geometr├¡a dentro de
        // este radio alrededor del ojo (w = 0 en editor => recorte desactivado).
        let camera_clip_radius =
            if self.snapshot_camera.is_none() && self.uses_player_fps_viewport() {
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
            // Hist├│rico: el pase de sombras proyecta contra la ranura 0. La matriz de la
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
                // Modo de reflejos: 0 = Off, 1 = SSR, 2 = RT. RT es "activo" con >= 0.5;
                // SSR se distingue con ~= 1.0 para que el forward recupere spec directo y
                // sondas como fallback sin tocar el camino RT.
                if raytracing {
                    2.0
                } else if ssr {
                    1.0
                } else {
                    0.0
                },
                // La capa de Grass va en el uniforme: `tex_layer_pad.w` tambi├®n es el IOR
                // y, si queda en 0, el shader lee el checker del editor.
                // Lleva además la capa base de normales cuando el tier usa relieve.
                crate::engine3d::config_3d::worldgen::terrain_layer_code(
                    self.worldgen.material_base,
                    self.worldgen.normal_base.filter(|_| {
                        crate::engine3d::config_3d::worldgen::terrain_normals_enabled(
                            self.graphics_texture_tier,
                        )
                    }),
                ),
            ],
            shadow_bias: self.scene_shadow_bias(),
            aura_color: {
                let [r, g, b] = self.interaction_highlight_color;
                // w = seconds, for the water waves.
                let time = self.water.clock();
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, time]
            },
            cascade_view_proj: cascades.matrices,
            cascade_splits: cascades.splits,
            cascade_extent: cascades.extents,
            cascade_params: cascades.params,
        };
        self.prev_view_proj = vp_stable;
        let scene_bytes = bytemuck::bytes_of(&scene_uni);

        // ÔöÇÔöÇ Part├¡culas GPU-driven (F1: fuego) ÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇ
        // Cada lote avanza el `sim_step` propio del emisor (precisi├│n 1 del plan), as├¡
        // que solo se construyen cuando este frame realmente va a simular. La base de
        // c├ímara sale de la matriz de vista (V es ortonormal: sus filas 0/1 son right/up
        // de c├ímara en mundo).
        phase!(phase, "render/particle_batches");
        let view_t = view.transpose();
        let particle_camera = crate::engine3d::vulkan::ParticleCamera {
            view_proj,
            cam_right: [view_t.x_axis.x, view_t.x_axis.y, view_t.x_axis.z, 0.0],
            cam_up: [view_t.y_axis.x, view_t.y_axis.y, view_t.y_axis.z, 0.0],
            near_far: [self.camera.near, self.camera.far],
        };
        let particle_batches = self.collect_particle_batches([eye.x, eye.y, eye.z]);

        // ── Point lights (MaterialKind::Light) ──
        let light_sources = self.particles.point_light_sources(self.water.clock());
        let selected_lights =
            crate::engine3d::particles::select_point_lights(&light_sources, [eye.x, eye.y, eye.z]);
        let point_lights =
            crate::engine3d::vulkan::PointLightsUniform::from_selected(&selected_lights);
        let point_casters =
            crate::engine3d::engine::render::shadow_cull::PointLightCulling::from_selected(
                &selected_lights,
            );

        // ÔöÇÔöÇ Datos del frame (locales) ÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇÔöÇ
        phase!(phase, "render/collect_scene");
        let frustum_vp = {
            let raw = self
                .camera_to_uniform_at_anchor(self.orbit_view_anchor(), aspect)
                .view_proj;
            Mat4::from_cols_array_2d(&raw)
        };
        // Un caster fuera de pantalla puede proyectar sombra dentro de la vista si
        // est├í aguas arriba del sol. Ampliamos su AABB por la direcci├│n de luz y
        // conservamos esas entidades solo para el shadow map (ver `forward_ids`).
        let shadows_drawn = !snapshot
            && self.shadow_tier != ShadowTier::Off
            && self.sun_above_horizon()
            && !self.sun_hidden;
        let shadows = if shadows_drawn {
            let (thresholds, levels) = self.model_lod_thresholds();
            // Nothing receives a shadow below the lowest thing of the scene.
            let floor = self
                .static_scene
                .per_frame_ids()
                .filter_map(|id| self.world.get::<crate::engine3d::ecs::Transform>(id))
                .fold(self.static_scene.floor(), |floor, t| {
                    floor.min(t.position.y)
                });
            ShadowCulling::new(
                &cascades.camera,
                &cascades.splits[..cascades.count],
                &cascades.extents[..cascades.count],
                self.active_shadow_map_size(),
                self.directional_light_dir,
                self.shadow_caster_margin_m(),
                if floor.is_finite() {
                    floor
                } else {
                    f32::NEG_INFINITY
                },
                &thresholds[..levels],
            )
        } else {
            ShadowCulling::default()
        };

        let caster_volume = shadows.union;
        let (static_scene, partitioned) = self.collect_scene_partitioned(
            &frustum_vp,
            eye,
            caster_volume,
            point_casters,
            &probe_fields,
        );

        // ÔöÇÔöÇ Probes: ranuras estables + catch-up / round-robin (una sonda por frame) ÔöÇÔöÇ
        phase!(phase, "render/probe_captures");
        let probe_captures = self.collect_probe_captures(&probe_list, probes_active);
        phase!(phase, "render/prepare_gizmos");
        if ui_visible {
            self.prepare_frame_gizmos(&probe_list, aspect);
        }

        // Geometr├¡a skinned trazable: se re-deforma cada pocos frames (ver
        // `SKINNED_TRACE_REFRESH_FRAMES`) porque rehacer el BVH en cada frame con un personaje
        // animado cuesta m├ís de lo que un reflejo puede notar. El TLAS reutiliza esas mismas poses,
        // as├¡ que BVH y hardware ven exactamente la misma silueta.
        //
        // Va aqu├¡, antes de enlazar `self.meshes`/texturas en los lotes: este paso crea y escribe
        // buffers GPU (necesita `&mut self`) y a partir de `static_batches` el `State` est├í
        // prestado hasta el final del frame.
        phase!(phase, "render/rt_skinned");
        if side_effects {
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
                        // HW RT usa el BLAS de posiciones poseadas; no deforma tri├íngulos para el BVH.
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
        }

        phase!(phase, "render/ground_cover");
        let view_rows = view.transpose();
        if side_effects {
            self.ground_cover_update(eye, -view_rows.z_axis.truncate());
        }

        let skinned_levels = self.skinned_lod_levels(eye);

        phase!(phase, "render/static_batches");
        let ghost_instances = self.build_tool_ghost_overlay();
        let super::frame_batches::StaticMeshBatches {
            forward: mut static_batches,
            casters: shadow_static_batches,
            shadow_draws,
            point_shadow_draws: point_shadow_static_draws,
            transparent: static_transparent_batches,
        } = super::frame_batches::build_static_mesh_batches(
            &self.meshes,
            &self.runtime_lods,
            &self.mesh_lod_variants,
            &static_scene,
            &partitioned,
            &ghost_instances,
            &shadows,
            &point_casters,
        );
        // Sin sombra propia: solo entran en los lotes del pase visible.
        self.worldgen.ground_cover.push_batches(&mut static_batches);

        // ÔöÇÔöÇ Instancias skinned (modelos animados por joints) ÔöÇÔöÇ
        // Se recolectan las piezas visibles y se agrupan DESPU├ëS: las del
        // mismo activo/pieza/geometr├¡a comparten draw (una instancia por
        // personaje, cada una con su paleta parcheada por `prepare_uploads`).
        // El pase transparente NO se agrupa: el orden entre draws afecta al
        // blend y se conserva el orden de recolecci├│n pieza a pieza.
        phase!(phase, "render/skinned_pieces");
        let mut pieces: Vec<SkinnedPiece> = Vec::new();
        let skinned_frustum = FrustumPlanes::from_view_proj(&frustum_vp);

        for (&id, binding) in &self.model_animation_bindings {
            let Some(transform) = self.world.get::<crate::engine3d::ecs::Transform>(id) else {
                continue;
            };
            if self.sun_entity == Some(id)
                || self.is_quick_build_ghost(id)
                || self.world.get::<crate::engine3d::ecs::Hidden>(id).is_some()
            {
                continue;
            }
            let is_ground = self
                .world
                .get::<crate::engine3d::ecs::NameComponent>(id)
                .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
            let (mesh_center, mesh_half) = if is_ground {
                (transform.position, transform.scale.abs() * 0.5)
            } else {
                let bounds = self.entity_world_render_bounds(id, transform);
                (bounds.cull_center, bounds.cull_half)
            };
            if !is_ground
                && !self
                    .world_bounds_3d
                    .intersects_world_aabb(mesh_center, mesh_half)
            {
                continue;
            }
            let strict = is_ground || skinned_frustum.intersects_aabb(mesh_center, mesh_half);
            let caster = strict
                || caster_volume
                    .is_some_and(|volume| volume.intersects_aabb(mesh_center, mesh_half))
                || point_casters.intersects_aabb(mesh_center, mesh_half);
            if !strict && !caster {
                continue;
            }
            let casts_shadow = caster && !entity_skips_shadow_cast(self, id);
            // En un cambio de nivel se dibujan los dos, con fundido.
            let choice = skinned_levels.get(&id);
            let level = choice.map_or(0, |choice| choice.level);
            let lods = match choice.and_then(|choice| choice.fading) {
                Some((from, progress)) => [
                    Some((level, fade_in_code(progress))),
                    Some((from, fade_out_code(progress, false))),
                ],
                None => [Some((level, 0.0)), None],
            };
            let is_selected =
                self.selected_entity == Some(id) || self.selected_entities.contains(&id);
            let is_hovered = !self.suppress_mouse_hover && self.hovered_entity == Some(id);
            let flag = self.editor_selection_flag(id, is_selected, is_hovered);
            for (part, &gpu_idx) in binding.part_gpu_indices.iter().enumerate() {
                let layer = binding
                    .part_tex_layers
                    .get(part)
                    .copied()
                    .unwrap_or(binding.tex_layer);
                // El n├║mero de capa se repite entre el array est├índar y los de
                // bloques: resolverlo por b├║squeda en `tex_layers` dar├¡a el primer
                // ├¡ndice (del estándar) y enlazar├¡a el set equivocado. Cada pieza trae su
                // capa marcada: la marca decide el descriptor set por pieza.
                let albedo = crate::engine3d::texture::AlbedoArray::from_layer(layer);
                let mut inst =
                    crate::engine3d::mesh::InstanceData::new(transform.to_matrix(), flag, layer);
                // Cada material map puede vivir en el array est├índar o en el de modelos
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
                // BLEND (glTF) siempre al lote transparente: en opaco el shader
                // descartaría sus texels con alfa < 0.98 (pelo de tarjetas).
                let transparent = inst.flag_pad[1] < 0.98 || inst.alpha_params[1] > 1.5;
                let needs_forward = strict;
                for &(level, fade) in lods.iter().flatten() {
                    // En un fundido solo proyecta sombra el nivel entrante.
                    let needs_shadow = casts_shadow && !transparent && fade_casts_shadow(fade);
                    if !needs_forward && !needs_shadow {
                        continue;
                    }
                    // Sin entrada GPU no hay geometría que agrupar ni dibujar.
                    let Some(entry) = self.skinned_gpu_meshes.get(gpu_idx) else {
                        continue;
                    };
                    let Some(mesh) = entry.mesh.as_ref() else {
                        continue;
                    };
                    let level = level as u8;
                    inst.alpha_params[3] = fade;
                    pieces.push(SkinnedPiece {
                        gpu_idx,
                        inst: crate::engine3d::mesh::SkinnedInstanceData::from_instance(&inst),
                        albedo,
                        transparent,
                        needs_forward,
                        needs_shadow,
                        asset: binding.asset_path.clone(),
                        part,
                        verts: mesh.vertex_buffer.size
                            / std::mem::size_of::<crate::engine3d::mesh::GpuSkinnedVertex>() as u64,
                        indices: mesh.lod_indices(level).1,
                        level,
                        cull_center: mesh_center,
                        cull_half: mesh_half,
                    });
                }
            }
        }
        // Agrupar y volcar a arenas en dos fases: primero arenas + metadatos
        // (los `palettes` de cada lote apuntan a `palettes_store`, que ya no
        // muta al construir los lotes), despu├®s los `SkinnedBatch`. El
        // representante de cada grupo aporta VBO/IBO: bytes id├®nticos para
        // todo el grupo por construcci├│n de la clave (activo+pieza+geometr├¡a).
        phase!(phase, "render/skinned_batches");
        let mut skinned_arena: Vec<u8> = Vec::new();
        let mut shadow_arena: Vec<u8> = Vec::new();
        let mut palettes_store: Vec<Vec<&[[[f32; 4]; 4]]>> = Vec::new();
        let mut fwd_metas: Vec<BatchMeta> = Vec::new();
        let mut trans_metas: Vec<BatchMeta> = Vec::new();
        let mut shadow_metas: Vec<BatchMeta> = Vec::new();
        let mut shadow_bounds: Vec<Vec<(GlamVec3, GlamVec3)>> = Vec::new();
        let first_person = self.first_person_view_active();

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
                pals.push(self.skinned_gpu_meshes[piece.gpu_idx].view_palette(first_person));
            }
            let first = &pieces[fwd_idxs[group[0]]];
            palettes_store.push(pals);
            fwd_metas.push(BatchMeta {
                rep: first.gpu_idx,
                level: first.level,
                offset,
                len: skinned_arena.len() - offset,
                count: group.len() as u32,
                albedo: first.albedo,
                pal_slot: palettes_store.len() - 1,
            });
        }
        // Transparente: un lote unitario por pieza, en orden de recolecci├│n
        // (el blend entre personajes no debe reordenarse al agrupar).
        for piece in pieces.iter().filter(|p| p.needs_forward && p.transparent) {
            let offset = skinned_arena.len();
            skinned_arena.extend_from_slice(bytemuck::bytes_of(&piece.inst));
            palettes_store.push(vec![
                self.skinned_gpu_meshes[piece.gpu_idx].view_palette(first_person),
            ]);
            trans_metas.push(BatchMeta {
                rep: piece.gpu_idx,
                level: piece.level,
                offset,
                len: skinned_arena.len() - offset,
                count: 1,
                albedo: piece.albedo,
                pal_slot: palettes_store.len() - 1,
            });
        }
        // Shadow instanciado: misma identidad de pieza que el forward pero
        // sin `albedo` en la clave (el pase de sombras enlaza el set vac├¡o).
        // Arena propia: los grupos de shadow pueden diferir de los forward
        // (casters fuera de c├ímara sin draw forward).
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
                level: first.level,
                offset,
                len: shadow_arena.len() - offset,
                count: group.len() as u32,
                albedo: first.albedo,
                pal_slot: palettes_store.len() - 1,
            });
            shadow_bounds.push(
                group
                    .iter()
                    .map(|&g| {
                        let piece = &pieces[sh_idxs[g]];
                        (piece.cull_center, piece.cull_half)
                    })
                    .collect(),
            );
        }

        let mut skinned_batches: Vec<SkinnedBatch> = Vec::new();
        for meta in &fwd_metas {
            let Some(entry) = self.skinned_gpu_meshes.get(meta.rep) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            let (index, index_count) = mesh.lod_indices(meta.level);
            skinned_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index,
                index_count,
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
            let (index, index_count) = mesh.lod_indices(meta.level);
            skinned_transparent_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index,
                index_count,
                instances: &skinned_arena[meta.offset..meta.offset + meta.len],
                instance_count: meta.count,
                palettes: &palettes_store[meta.pal_slot],
                albedo: meta.albedo,
            });
        }
        let mut shadow_skinned_batches: Vec<SkinnedBatch> = Vec::new();
        let any_point_shadow = !point_casters.is_empty();
        let mut point_shadow_skinned_draws: Vec<Vec<crate::engine3d::vulkan::SkinnedShadowDraw>> =
            if any_point_shadow {
                (0..MAX_SHADOWED_POINT_LIGHTS * POINT_SHADOW_FACES)
                    .map(|_| Vec::new())
                    .collect()
            } else {
                Vec::new()
            };
        for (meta_index, meta) in shadow_metas.iter().enumerate() {
            let Some(entry) = self.skinned_gpu_meshes.get(meta.rep) else {
                continue;
            };
            let Some(mesh) = entry.mesh.as_ref() else {
                continue;
            };
            let (index, index_count) = mesh.lod_indices(meta.level);
            let batch_index = shadow_skinned_batches.len();
            shadow_skinned_batches.push(SkinnedBatch {
                vertex: &mesh.vertex_buffer,
                index,
                index_count,
                instances: &shadow_arena[meta.offset..meta.offset + meta.len],
                instance_count: meta.count,
                palettes: &palettes_store[meta.pal_slot],
                albedo: meta.albedo,
            });
            if !any_point_shadow {
                continue;
            }
            let Some(bounds) = shadow_bounds.get(meta_index) else {
                continue;
            };
            for slot in 0..MAX_SHADOWED_POINT_LIGHTS {
                let Some(light) = point_casters.get(slot) else {
                    continue;
                };
                for face in 0..POINT_SHADOW_FACES {
                    let draws = &mut point_shadow_skinned_draws[slot * POINT_SHADOW_FACES + face];
                    face_instance_runs(bounds, light, face, |first, count| {
                        draws.push(crate::engine3d::vulkan::SkinnedShadowDraw {
                            batch: batch_index,
                            first,
                            count,
                        });
                    });
                }
            }
        }

        // ── Overlays gizmo ──
        phase!(phase, "render/gizmo_batches");
        let gizmo_vp = self
            .camera_to_uniform_at_anchor(self.orbit_view_anchor(), aspect)
            .view_proj;
        let world_uni_bytes =
            bytemuck::cast_slice(&crate::engine3d::gizmo::gizmo_uniform_world(gizmo_vp)).to_vec();
        let identity_uni_bytes =
            bytemuck::cast_slice(&crate::engine3d::gizmo::GIZMO_UNIFORM_IDENTITY).to_vec();

        let mut gizmos: Vec<crate::engine3d::vulkan::GizmoBatch> = Vec::new();

        if self.debug_mode
            && !self.preview_playing
            && self.collision_overlay_buffer.vertex_count > 0
        {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.collision_overlay_buffer.vertex_buffer,
                vertex_count: self.collision_overlay_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: true,
            });
        }

        if (!self.preview_playing || self.debug_mode) && self.probe_gizmo_buffer.vertex_count > 0 {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.probe_gizmo_buffer.vertex_buffer,
                vertex_count: self.probe_gizmo_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: true,
            });
        }

        if !self.preview_playing
            && !self.player_ui_edit_active
            && self.has_play_character()
            && self.fps_frustum_buffer.vertex_count > 0
        {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.fps_frustum_buffer.vertex_buffer,
                vertex_count: self.fps_frustum_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: true,
            });
        }

        if !self.preview_playing
            && !self.player_ui_edit_active
            && !self.agent_cameras.is_empty()
            && self.agent_camera_frustum_buffer.vertex_count > 0
        {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.agent_camera_frustum_buffer.vertex_buffer,
                vertex_count: self.agent_camera_frustum_buffer.vertex_count,
                uniform: &world_uni_bytes,
                lines: true,
            });
        }

        if !self.preview_playing && !self.player_ui_edit_active {
            if self.skeleton_overlay_buffer.vertex_count > 0 {
                gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                    vertices: &self.skeleton_overlay_buffer.vertex_buffer,
                    vertex_count: self.skeleton_overlay_buffer.vertex_count,
                    uniform: &world_uni_bytes,
                    lines: true,
                });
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
        if (!self.preview_playing || self.debug_mode)
            && !self.player_ui_edit_active
            && self.emitter_hover_overlay.vertex_count > 0
        {
            gizmos.push(crate::engine3d::vulkan::GizmoBatch {
                vertices: &self.emitter_hover_overlay.vertex_buffer,
                vertex_count: self.emitter_hover_overlay.vertex_count,
                uniform: &world_uni_bytes,
                lines: false,
            });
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
            let (gizmo_scale, axis_start) = match self.transform_gizmo.mode() {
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
            let hovered = if self.suppress_mouse_hover {
                -1.0
            } else {
                self.hovered_gizmo_axis.map(|a| a as f32).unwrap_or(-1.0)
            };
            let active = self.active_gizmo_axis.map(|a| a as f32).unwrap_or(-1.0);
            let uniform = crate::engine3d::gizmo::gizmo_uniform(
                gizmo_vp,
                model.to_cols_array_2d(),
                hovered,
                active,
                axis_start,
            );
            transform_uniform_bytes = bytemuck::cast_slice(&uniform).to_vec();
            let buffer = match self.transform_gizmo.mode() {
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
            && !self.suppress_mouse_hover
            && (self.terraform_is_active() || self.sculpt_is_active())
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
        if self.player_ui_hud_visible() || (self.scene_stream_active() && !self.embedded) {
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
        phase!(phase, "render/hud_batches");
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

        phase!(phase, "render/rt_scene");
        // Con RT por hardware el TLAS ya tiene las instancias: no hace falta deformar
        // todos los triángulos ni reconstruir el BVH software cada vez que algo se mueve.
        let hw_rt = raytracing && self.vulkan.hw_rt();
        let mut rt_static = std::mem::take(&mut self.static_scene.rt);
        let mut rt_records = Vec::new();
        // Los primeros `rt_static_count` registros son los estáticos retenidos.
        let mut rt_static_count = 0;
        if raytracing {
            rt_static.refresh(self, static_scene.stamp, &static_scene.batches, hw_rt);
            rt_records.extend_from_slice(&rt_static.records);
            rt_static_count = rt_records.len();
            rt_records.extend(collect_rt_instances(
                self,
                &partitioned.opaque,
                &partitioned.opaque_no_shadow,
            ));
        }
        let packed_materials: Vec<RtMaterialGpu> = if hw_rt {
            self.rt_scene_cache = None;
            pack_rt_materials(self, &rt_static.materials, &rt_records[rt_static_count..])
        } else {
            Vec::new()
        };
        let rt_blob: Option<Arc<RtSceneBlob>> = if raytracing && !hw_rt {
            let mut hasher = DefaultHasher::new();
            rt_static.hash.hash(&mut hasher);
            rt_scene_hash(self, &rt_records[rt_static_count..]).hash(&mut hasher);
            let hash = hasher.finish();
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
            if !snapshot {
                self.rt_scene_cache = None;
            }
            None
        } else {
            None
        };

        self.static_scene.rt = rt_static;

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
        // Reflejos trazados por hardware para lo skinned: mismas poses que ya calcul├│ el
        // refresco del BVH, con su propio BLAS (UPDATE en el command buffer del frame que
        // cambi├│ la pose, sin submit ni fence extra).
        // La clave no colisiona con `mesh_idx` de los lotes est├íticos por el bit alto.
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

        let packed_material_bytes: &[u8] = bytemuck::cast_slice(&packed_materials);
        let (bvh_nodes, bvh_node_count, bvh_tris, bvh_tri_count, materials, material_count) =
            super::frame_batches::resolve_rt_scene_data(
                rt_blob.as_ref(),
                hw_rt,
                packed_material_bytes,
                packed_materials.len() as u32,
            );

        phase!(phase, "render/frame_input");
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

        let (rtx, ssr_preset) = if snapshot {
            let mut rtx = self.rtx_preset();
            rtx.resolution_scale = 1.0;
            let mut ssr_preset = self.ssr_preset();
            ssr_preset.resolution_scale = 1.0;
            (rtx, ssr_preset)
        } else {
            (self.rtx_preset(), self.ssr_preset())
        };
        let input = crate::engine3d::vulkan::FrameInput {
            scene: scene_bytes,
            sky: self.sky_uniform_for_frame(),
            sun_above_horizon: self.sun_above_horizon() && !self.sun_hidden,
            shadows: shadows_drawn,
            shadow_map_size: if snapshot {
                crate::engine3d::engine::SHADOW_MAP_SIZE
            } else {
                self.active_shadow_map_size()
            },
            shadow_cascades: cascades.count,
            msaa_samples: if snapshot { 1 } else { self.msaa_sample_count },
            ssaa_scale: if snapshot { 1.0 } else { self.ssaa_scale },
            debug_ssr_view: !snapshot
                && self.reflection_debug_view == ReflectionDebugView::SsrDebug,
            debug_rt_view: !snapshot && self.reflection_debug_view == ReflectionDebugView::RtDebug,
            taa_enabled,
            taa_blend: if snapshot { 0.0 } else { self.taa_blend },
            camera_filters: if capture && !self.capture_include_ui {
                rai_engine_core::camera_filters::CameraFilters::default()
            } else {
                self.camera_filters
            },
            reflections,
            ssr,
            raytracing,
            rtx,
            ssr_preset,
            probe_captures: &probe_captures,
            static_batches: &static_batches,
            shadow_static_batches: &shadow_static_batches,
            shadow_draws: &shadow_draws,
            point_shadow_static_draws: &point_shadow_static_draws,
            point_shadow_skinned_draws: &point_shadow_skinned_draws,
            underwater: if capture && !self.capture_include_ui {
                None
            } else {
                self.underwater_tint(eye)
            },
            static_transparent_batches: &static_transparent_batches,
            skinned_batches: &skinned_batches,
            shadow_skinned_batches: &shadow_skinned_batches,
            skinned_transparent_batches: &skinned_transparent_batches,
            gizmos: if ui_visible { gizmos.as_slice() } else { &[] },
            hud_vertex: if ui_visible { hud_vertex } else { None },
            hud_index: if ui_visible { hud_index } else { None },
            hud_index_count: if ui_visible { hud_index_count } else { 0 },
            hud_instances: if ui_visible { hud_instances } else { &[] },
            hud_instance_count: if ui_visible { hud_instance_count } else { 0 },
            hud_atlas: if ui_visible { hud_atlas } else { None },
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
            point_lights: &point_lights,
            particles: &particle_batches,
            particle_camera,
            volumetric_center: [eye.x, eye.y, eye.z],
            volumetric_light_dir: {
                let d = self.scene_light_dir();
                [d[0], d[1], d[2]]
            },
            volumetric_resolution: if !snapshot && self.shadow_tier.volumetric_enabled() {
                self.shadow_tier.volumetric_resolution()
            } else {
                0
            },
            volumetric_steps: self.shadow_tier.volumetric_steps(),
            volumetric_blend: self.shadow_tier.volumetric_blend(),
        };

        // `last_draw_calls` refleja los lotes que este frame envía al renderer,
        // antes de grabarlo.
        phase!(phase, "render/count_load");
        self.last_draw_calls = count_frame_draws(&input);
        phase!(phase, "render/record");

        self.frame_renderer
            .as_mut()
            .expect("FrameRenderer no inicializado")
            .record(frame, &input)
            .map_err(|error| {
                log::error!("no se pudo grabar el frame: {}", first_line(&error.message));
                Validation
            })?;
        phase!(phase, "render/drop_batches");
        // End `input` borrow before dropping the backing buffers it references.
        let _ = input;
        drop((
            rt,
            gizmos,
            static_batches,
            shadow_static_batches,
            shadow_draws,
            point_shadow_static_draws,
            point_shadow_skinned_draws,
            static_transparent_batches,
            skinned_batches,
            shadow_skinned_batches,
            skinned_transparent_batches,
        ));
        self.static_scene.assembly = static_scene;

        // HUD egui del juego (todos los tipos del Player UI): pase sobre la
        // escena en el mismo command buffer, antes de `finish_present` en
        // standalone o del pase egui del editor en embebido. Mismo camino
        // en ambos contextos: solo cambian el rect del `frame` y los
        // eventos ya traducidos que entrega el host.
        phase!(phase, "render/egui_hud");
        if ui_visible {
            if capture {
                self.render_egui_hud_capture(frame);
            } else {
                self.render_egui_hud(frame);
            }
        }
        #[cfg(feature = "profiling")]
        drop(phase);
        Ok(())
    }
}
