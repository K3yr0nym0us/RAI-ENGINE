//! Miniaturas de modelos de la biblioteca: cola no bloqueante y encuadre.
//!
//! El trabajo GPU real vive en `vulkan/frame/thumbnail.rs`; este módulo decide
//! qué modelo se pinta, con qué cámara y cuándo se puede lanzar el siguiente.
//! Nunca espera a la GPU: como mucho se atiende una miniatura por frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use glam::{Mat4, Vec3};

use crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome;
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::mesh::InstanceData;
use crate::engine3d::texture::AlbedoArray;
use crate::engine3d::vulkan::{MeshBatch, ThumbnailOutcome};

use super::{SceneUniforms, State};

/// Lado mínimo/máximo aceptado para una miniatura (px).
pub const THUMBNAIL_MIN_SIZE: u32 = 32;
pub const THUMBNAIL_MAX_SIZE: u32 = 128;
/// Espera entre reintentos mientras el modelo termina de importarse/subirse.
/// No hay timeout por reloj: una petición en `Pending` espera el estado listo
/// (importación/precarga en curso), porque bajo importación múltiple el bake
/// y la subida GPU de un modelo tardan legítimamente más que cualquier
/// plazo fijo; el tick salta las peticiones pendientes en vez de bloquear la
/// cola tras ellas, y solo los errores duros cierran una petición.
const THUMBNAIL_RETRY: Duration = Duration::from_millis(250);
/// FOV vertical del encuadre: un poco cerrado para que el modelo llene la tarjeta.
const THUMBNAIL_FOV_Y: f32 = 30.0_f32.to_radians();

#[derive(Clone, Debug)]
struct ThumbnailRequest {
    model_id: String,
    size: u32,
    request_id: u64,
    /// Asked by the game for an item icon, not by the editor.
    item_icon: bool,
    /// Próximo intento de dejar el modelo en la caché GPU (evita reintentar y
    /// reenviar progreso de carga en cada frame).
    next_retry: Instant,
}

/// Peticiones pendientes; el renderer avisa cuando la anterior terminó.
#[derive(Default)]
pub struct ModelThumbnailQueue {
    pending: VecDeque<ThumbnailRequest>,
}

/// Request id of item icons; editor ids count up from zero.
const ITEM_ICON_REQUEST: u64 = u64::MAX;

impl State {
    /// Encola una petición del editor. Si la anterior del mismo modelo sigue en
    /// cola se queda con el request id más reciente: el editor descarta las
    /// respuestas viejas.
    pub fn queue_model_thumbnail(&mut self, model_id: String, size: u32, request_id: u64) {
        let size = size.clamp(THUMBNAIL_MIN_SIZE, THUMBNAIL_MAX_SIZE);
        if let Some(existing) = self
            .model_thumbnail_queue
            .pending
            .iter_mut()
            .find(|request| request.model_id == model_id && !request.item_icon)
        {
            existing.size = size;
            existing.request_id = request_id;
            existing.next_retry = Instant::now();
            return;
        }
        self.model_thumbnail_queue
            .pending
            .push_back(ThumbnailRequest {
                model_id,
                size,
                request_id,
                item_icon: false,
                next_retry: Instant::now(),
            });
    }

    pub(crate) fn queue_item_icon_thumbnail(&mut self, model_id: String, size: u32) {
        self.model_thumbnail_queue
            .pending
            .push_back(ThumbnailRequest {
                model_id,
                size: size.clamp(THUMBNAIL_MIN_SIZE, THUMBNAIL_MAX_SIZE),
                request_id: ITEM_ICON_REQUEST,
                item_icon: true,
                next_retry: Instant::now(),
            });
    }

    /// Presupuesto por frame: o drena una miniatura terminada o lanza otra.
    /// Nunca espera a la GPU ni bloquea el hilo del motor. Las peticiones en
    /// `Pending` no bloquean la cola: se escanea hasta la primera cuyo modelo
    /// esté listo, porque su importación/subida puede tardar mucho más que
    /// las demás (bake y precarga GPU en curso bajo importación múltiple).
    pub fn tick_model_thumbnail(&mut self) {
        let Some(renderer) = self.frame_renderer.as_mut() else {
            return;
        };
        if let Some(outcome) = renderer.poll_model_thumbnail() {
            if outcome.request_id == ITEM_ICON_REQUEST {
                if let Some(error) = &outcome.error {
                    log::warn!("[miniatura] {}: {error}", outcome.model_id);
                }
                self.finish_item_icon(&outcome.model_id, outcome.size, outcome.rgba);
            } else {
                emit_outcome(outcome);
            }
            return;
        }
        if renderer.thumbnail_busy() {
            return;
        }
        if self.model_thumbnail_queue.pending.is_empty() {
            return;
        }
        // Con un array de bloques en staging, las subidas van a la imagen
        // nueva pero los descriptores siguen enlazando la vieja: capturar ahí
        // leería capas sin definir de la imagen enlazada. Se reintenta al
        // enlazar el array (fin del repack del tier).
        if self.block_array_staging_pending() {
            return;
        }
        let mut index = 0;
        while index < self.model_thumbnail_queue.pending.len() {
            if Instant::now() < self.model_thumbnail_queue.pending[index].next_retry {
                index += 1;
                continue;
            }
            self.model_thumbnail_queue.pending[index].next_retry = Instant::now() + THUMBNAIL_RETRY;
            let request = self.model_thumbnail_queue.pending[index].clone();
            match self.try_ensure_static_model_cached(&request.model_id) {
                Ok(StaticModelCacheOutcome::Ready) => {
                    self.render_model_thumbnail(&request);
                    return;
                }
                // La importación/subida sigue en curso: se reintenta cuando
                // toque y no tapa a los modelos ya listos de detrás.
                Ok(StaticModelCacheOutcome::Pending) => {
                    index += 1;
                }
                Err(message) => {
                    self.model_thumbnail_queue.pending.remove(index);
                    emit_error(request.model_id, request.request_id, message);
                    return;
                }
            }
        }
    }

    /// `true` si algún array de bloques tiene una imagen `staged` pendiente
    /// de enlazar (repack de tier en curso).
    fn block_array_staging_pending(&self) -> bool {
        [
            self.model_texture_array.as_ref(),
            self.mid_model_texture_array.as_ref(),
            self.normal_texture_array.as_ref(),
            self.mid_normal_texture_array.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|array| array.has_staged_image())
    }

    /// Retira la petición concreta (ya no siempre es la del frente: el tick
    /// escanea las pendientes en orden).
    fn remove_thumbnail_request(&mut self, request: &ThumbnailRequest) {
        if let Some(position) = self
            .model_thumbnail_queue
            .pending
            .iter()
            .position(|pending| {
                pending.model_id == request.model_id && pending.request_id == request.request_id
            })
        {
            self.model_thumbnail_queue.pending.remove(position);
        }
    }

    fn render_model_thumbnail(&mut self, request: &ThumbnailRequest) {
        let Some(parts) = self.cached_static_model_parts(&request.model_id) else {
            self.remove_thumbnail_request(request);
            emit_error(
                request.model_id.clone(),
                request.request_id,
                "El modelo no está en la caché GPU".to_string(),
            );
            return;
        };
        let parts: Vec<_> = parts.to_vec();
        if parts.is_empty() {
            self.remove_thumbnail_request(request);
            emit_error(
                request.model_id.clone(),
                request.request_id,
                "El modelo no tiene piezas dibujables".to_string(),
            );
            return;
        }
        let bounds = self
            .cached_model_bounds(&request.model_id)
            .unwrap_or(([-1.0; 3], [1.0; 3]));
        let scene = thumbnail_scene(bounds);

        // Una instancia por pieza con su capa de albedo y sus material maps.
        let mut specs: Vec<(usize, AlbedoArray, InstanceData)> = Vec::with_capacity(parts.len());
        for part in &parts {
            let layer = self.texture_layer_for(part.tex_idx);
            let mut instance = InstanceData::new(Mat4::IDENTITY, 0.0, layer);
            if part.roughness >= 0.0 {
                instance.flag_pad[3] = part.roughness;
                instance.tex_layer_pad[1] = part.metallic;
                instance.tex_layer_pad[3] = part.ior;
            }
            instance.base_color_factor = part.base_color_factor;
            instance.emissive_factor = [
                part.emissive_factor[0],
                part.emissive_factor[1],
                part.emissive_factor[2],
                part.normal_scale,
            ];
            instance.material_maps = [
                material_layer(self, part.mr_tex_idx),
                material_layer(self, part.ao_tex_idx),
                material_layer(self, part.emissive_tex_idx),
                material_layer(self, part.normal_tex_idx),
            ];
            specs.push((part.mesh_idx, self.albedo_array_for(part.tex_idx), instance));
        }

        // Arena de instancias alineada a 256 B (requisito de los offsets de
        // instancia del forward) y lotes que la referencian ya estable.
        let mut arena: Vec<u8> = Vec::new();
        let mut spans: Vec<(usize, usize, usize, AlbedoArray)> = Vec::with_capacity(specs.len());
        for (mesh_idx, albedo, instance) in &specs {
            let offset = (arena.len() + 255) & !255;
            arena.resize(offset, 0);
            let bytes = bytemuck::bytes_of(instance);
            arena.extend_from_slice(bytes);
            spans.push((*mesh_idx, offset, bytes.len(), *albedo));
        }
        let mut batches: Vec<MeshBatch<'_>> = Vec::with_capacity(spans.len());
        for (mesh_idx, offset, len, albedo) in spans {
            let Some(mesh) = self.meshes.get(mesh_idx) else {
                continue;
            };
            batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: &arena[offset..offset + len],
                instance_count: 1,
                albedo,
            });
        }
        if batches.is_empty() {
            self.remove_thumbnail_request(request);
            emit_error(
                request.model_id.clone(),
                request.request_id,
                "Las mallas del modelo no están en GPU".to_string(),
            );
            return;
        }

        let maps_in_mid = self.texture_source_cap() > crate::engine3d::texture::MID_TEXTURE_SIZE;
        let Some(renderer) = self.frame_renderer.as_mut() else {
            return;
        };
        match renderer.record_model_thumbnail(
            request.model_id.clone(),
            request.request_id,
            request.size,
            bytemuck::bytes_of(&scene),
            &batches,
            maps_in_mid,
        ) {
            Ok(()) => {
                self.remove_thumbnail_request(request);
            }
            Err(error) => {
                self.remove_thumbnail_request(request);
                emit_error(
                    request.model_id.clone(),
                    request.request_id,
                    error.to_string(),
                );
            }
        }
    }
}

fn material_layer(state: &State, tex_idx: usize) -> f32 {
    super::render::batches::tex_layer_f32(state, tex_idx)
}

fn emit_outcome(outcome: ThumbnailOutcome) {
    send_event(&EngineEvent::ModelThumbnail {
        model_id: outcome.model_id,
        request_id: outcome.request_id,
        size: outcome.size,
        rgba: outcome.rgba,
        error: outcome.error,
    });
}

fn emit_error(model_id: String, request_id: u64, message: String) {
    log::warn!("[miniatura] {model_id}: {message}");
    send_event(&EngineEvent::ModelThumbnail {
        model_id,
        request_id,
        size: [0, 0],
        rgba: Vec::new(),
        error: Some(message),
    });
}

/// Cámara de encuadre: mira el centro del AABB desde una vista 3/4 y lo ajusta
/// al FOV vertical. Sin sombras ni reflejos (la miniatura es una sola malla).
fn thumbnail_scene(bounds: ([f32; 3], [f32; 3])) -> SceneUniforms {
    let min = Vec3::from_array(bounds.0);
    let max = Vec3::from_array(bounds.1);
    let center = (min + max) * 0.5;
    let radius = ((max - min).length() * 0.5).max(0.05);
    let distance = radius / (THUMBNAIL_FOV_Y * 0.5).sin() * 1.05;
    let eye = center + Vec3::new(1.0, 0.55, 1.2).normalize() * distance;
    let near = (distance - radius * 2.0).max(radius * 0.01).max(0.01);
    let far = (distance + radius * 3.0).max(near + 1.0);
    let view = Mat4::look_at_rh(eye, center, Vec3::Y);
    let projection = Mat4::perspective_rh(THUMBNAIL_FOV_Y, 1.0, near, far);
    let view_proj = (projection * view).to_cols_array_2d();
    let inv_view_proj = (projection * view).inverse().to_cols_array_2d();
    let light = Vec3::new(0.45, 0.8, 0.35).normalize();
    SceneUniforms {
        view_proj,
        view_proj_stable: view_proj,
        prev_view_proj: view_proj,
        inv_view_proj,
        cam_pos: [eye.x, eye.y, eye.z, 0.0],
        light_dir: [light.x, light.y, light.z, 0.35],
        // w = 0: sin sombras proyectadas (no hay shadow map en el encuadre).
        light_color: [1.0, 1.0, 1.0, 0.0],
        light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        light_params: [1.0, 0.0, 0.0, 0.0],
        jitter: [0.0; 4],
        depth_plane: [near, far, 0.0, 0.0],
        shadow_bias: [0.0; 4],
        aura_color: [0.0; 4],
        cascade_view_proj: [Mat4::IDENTITY.to_cols_array_2d(); 4],
        cascade_splits: [f32::MAX; 4],
        cascade_extent: [0.0; 4],
        cascade_params: [0.0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(scene: &SceneUniforms, point: Vec3) -> glam::Vec4 {
        Mat4::from_cols_array_2d(&scene.view_proj) * point.extend(1.0)
    }

    #[test]
    fn framing_camera_keeps_every_corner_inside_the_ndc() {
        let bounds = ([-2.0, 0.0, -1.0], [2.0, 3.0, 1.0]);
        let scene = thumbnail_scene(bounds);
        for x in [bounds.0[0], bounds.1[0]] {
            for y in [bounds.0[1], bounds.1[1]] {
                for z in [bounds.0[2], bounds.1[2]] {
                    let clip = project(&scene, Vec3::new(x, y, z));
                    assert!(clip.w > 0.0, "el vértice debe quedar delante de la cámara");
                    let ndc = clip.truncate() / clip.w;
                    assert!(
                        ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0 && (0.0..=1.0).contains(&ndc.z),
                        "vértice fuera del NDC: {ndc:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn degenerate_bounds_still_produce_a_valid_camera() {
        let scene = thumbnail_scene(([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]));
        assert!(scene.depth_plane[0] > 0.0);
        assert!(scene.depth_plane[1] > scene.depth_plane[0]);
        assert!(
            scene
                .view_proj
                .iter()
                .flatten()
                .all(|value| value.is_finite())
        );
    }
}
