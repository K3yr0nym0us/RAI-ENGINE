use std::collections::HashMap;

use ash::vk;

use super::super::accel::TlasSlot;
use super::super::error::{VulkanError, vk_error};
use super::gbuffer::{GbufferMask, GbufferPipeSet};
use super::layouts::SetLayouts;
use super::particles::ParticlePool;
use super::point_shadow::PointShadowCache;
use super::support::*;
use super::targets::Targets;
use super::thumbnail::ThumbnailPass;
use super::types::*;
use super::volumetric::VolumetricState;
use crate::engine3d::vulkan::gpu::{FrameTarget, GpuBuffer, GpuImage, SharedGpu, write_combined};

mod capture;
mod init;
mod record;

pub(crate) use self::capture::{
    encode_linear_rgba8_to_srgb_in_place, encode_linear_rgba8_to_srgb_keep_alpha,
};

pub struct FrameRenderer {
    pub(super) gpu: SharedGpu,
    pub(super) targets: Targets,
    pub(super) shaders: Vec<vk::ShaderModule>,
    pub(super) layouts: Vec<vk::PipelineLayout>,
    pub(super) pipelines: Vec<vk::Pipeline>,
    pub(super) pool: vk::DescriptorPool,
    /// Los `VkDescriptorSetLayout` del renderer. Se guardan porque hay que destruirlos: el leak que
    /// reportaba `vkDestroyDevice(): N leaked objects` al cerrar eran exactamente estos. Son 15
    /// campos pero 14 objetos (`taa` comparte layout con `full`; `sky_bg` y `ssr` son propios).
    pub(super) set_layouts: SetLayouts,
    pub(super) samplers: Vec<vk::Sampler>,
    pub(super) sets: DescriptorSets,
    pub(super) scene_ubo: [GpuBuffer; FRAMES],
    /// Point-light UBO per frame slot (binding 5 of the scene set).
    pub(super) light_ubo: [GpuBuffer; FRAMES],
    /// Real layout of the point-light shadow depth array.
    pub(super) point_shadow_layout: vk::ImageLayout,
    /// Cached shadow faces per slot (skipped when light anchor/range and casters are static).
    pub(super) point_shadow_cache: PointShadowCache,
    /// Shadow pipelines without back-face culling for the cube-face depth passes.
    pub(super) point_shadow_pipeline: vk::Pipeline,
    pub(super) point_shadow_skinned_pipeline: vk::Pipeline,
    /// Seis view-proj de sonda (binding 4 del set de escena) para el pase multiview.
    pub(super) probe_faces_ubo: [GpuBuffer; FRAMES],
    /// Forward/skinned con `view_mask` y `PROBE_MULTIVIEW = true` (solo con la feature).
    pub(super) probe_mv_forward: Option<vk::Pipeline>,
    pub(super) probe_mv_skinned: Option<vk::Pipeline>,
    pub(super) gizmo_ubo: [GpuBuffer; FRAMES],
    /// UBO del pase de reflejos (resolución reducida según el tier RTX).
    pub(super) rt_ubo: [GpuBuffer; FRAMES],
    /// UBO del pase de fondo (resolución completa). No puede compartir buffer con `rt_ubo`:
    /// ambos sets apuntan al mismo buffer y el último write ganaría para los dos dispatches.
    pub(super) rt_ubo_bg: [GpuBuffer; FRAMES],
    pub(super) bvh_ubo: [GpuBuffer; FRAMES],
    /// UBO del fondo en el fallback BVH (misma razón que `rt_ubo_bg`).
    pub(super) bvh_ubo_bg: [GpuBuffer; FRAMES],
    pub(super) instances: [GpuBuffer; FRAMES],
    pub(super) joints: [GpuBuffer; FRAMES],
    /// Per-slot storage buffers for HW RT/BVH: the sibling in-flight frame may still be
    /// tracing its own snapshot while this slot uploads the next one.
    pub(super) materials: [GpuBuffer; FRAMES],
    pub(super) geos: [GpuBuffer; FRAMES],
    pub(super) nodes: [GpuBuffer; FRAMES],
    pub(super) tris: [GpuBuffer; FRAMES],
    /// Mantiene vivo el buffer del SBT (su `Drop` libera la memoria).
    #[allow(dead_code)]
    pub(super) sbt: Option<GpuBuffer>,
    /// Imagen de albedo con la que está enlazado el descriptor set; evita reescribirlo cada frame.
    pub(super) albedo_image: vk::Image,
    /// Imagen enlazada en el set 4K y en `maps` b1. Sin array de modelos vale lo mismo
    /// que `albedo_image`; el centinela no decide si hay array (eso lo dice
    /// `FrameInput::model_albedo`).
    pub(super) model_albedo_image: vk::Image,
    /// Imagen enlazada en `maps` b2 (array BC5 de normales). Sin array de normales
    /// repite la del array estándar para no dejar el binding huérfano.
    pub(super) normal_map_image: vk::Image,
    /// Imagen enlazada en el set intermedio de albedo y en `mid_maps` b1.
    pub(super) mid_albedo_image: vk::Image,
    /// Imagen enlazada en `mid_maps` b2 (normales intermedias).
    pub(super) mid_normal_image: vk::Image,
    /// Imagen del atlas HUD enlazada a `sets.hud` (se escribe una sola vez por atlas).
    pub(super) hud_image: vk::Image,
    pub(super) rt_pipeline: vk::Pipeline,
    pub(super) bvh_pipeline: vk::Pipeline,
    pub(super) rt_layout: vk::PipelineLayout,
    pub(super) bvh_layout: vk::PipelineLayout,
    /// Cielo raster (`sky_bg.frag`) cuando RT está apagado: no despacha BVH vacío.
    pub(super) sky_bg_pipeline: vk::Pipeline,
    pub(super) sky_bg_layout: vk::PipelineLayout,
    pub(super) sbt_stride: u32,
    pub(super) sbt_address: u64,
    pub(super) blas_cache: HashMap<u64, BlasCacheEntry>,
    /// Monotonic counter of hardware-RT rebuild_tlas calls (wrapping u32), used as the
    /// BLAS cache clock for last-seen eviction.
    pub(super) rt_cache_frame: u32,
    /// Whether the last recorded frame had hardware RT enabled. Used to release TLAS/BLAS
    /// storage once on the RT on/off transition without waiting on every disabled frame.
    pub(super) rt_active: bool,
    /// Un TLAS por slot en vuelo: el fence del slot ya esperó, así se puede UPDATE in-place.
    pub(super) tlas: [TlasSlot; FRAMES],
    pub(super) history_slot: usize,
    pub(super) taa_frame: u32,
    pub(super) taa_history_valid: bool,
    /// Última combinación SSR/RT (bit 0 = SSR, bit 1 = RT) para invalidar el historial TAA.
    pub(super) last_reflection_mode: u8,
    /// Offscreen-only renderer (agent snapshots): its caller guarantees no work
    /// is in flight when targets/descriptors are rewritten, so it skips device waits.
    pub(super) offscreen: bool,
    /// Última imagen realmente presentada al swapchain (tras TAA/debug). `None` si aún no
    /// se ha renderizado ningún frame o si los targets se recrearon.
    pub(super) last_presented: Option<PresentedImage>,
    /// Escala de resolución del target de reflejos RT (del tier RTX).
    pub(super) rt_scale: f32,
    /// Escala de resolución del target SSR (del tier SSR).
    pub(super) ssr_scale: f32,
    /// Calidad de BVH con la que se construyó la caché de BLAS.
    pub(super) blas_fast_trace: bool,
    pub(super) static_offsets: Vec<u64>,
    /// Offsets de los lotes que escriben el shadow map. Es un SUBCONJUNTO filtrado
    /// de `static_batches`, así que no puede usar `static_offsets` (índice distinto).
    pub(super) shadow_offsets: Vec<u64>,
    pub(super) static_transparent_offsets: Vec<u64>,
    pub(super) skinned_offsets: Vec<u64>,
    /// Offsets de los casters skinned del shadow map. Las bases de paleta
    /// viajan por instancia (`SkinnedInstanceData::joint_base`), no por draw.
    pub(super) shadow_skinned_offsets: Vec<u64>,
    pub(super) skinned_transparent_offsets: Vec<u64>,
    pub(super) hud_offset: u64,
    /// Layout REAL de las imágenes de profundidad. Fuente única de verdad para las barreras:
    /// si un descriptor declara un layout distinto al que tiene la imagen, el resultado es
    /// contenido indefinido (los bloques negros en el cielo) y la validación lo reporta.
    pub(super) shadow_layout: vk::ImageLayout,
    pub(super) depth_layout: vk::ImageLayout,
    /// Lado actual del shadow map; coincide con `targets.shadow.extent.width`.
    pub(super) shadow_size: u32,
    /// Buffer mapeado de la sonda `RAI_SHADOW_DEBUG`: cuadrado central 32×32 de cada capa.
    pub(super) shadow_probe: Option<GpuBuffer>,
    /// Contador de copias de la sonda (informe cada 30 frames).
    pub(super) shadow_probe_tick: u32,
    /// Miniatura fuera de pantalla (una en vuelo como máximo), creada al primer uso.
    pub(super) thumbnail: Option<ThumbnailPass>,
    /// Muestras activas del G-buffer forward (1 = sin MSAA). Sigue al tier elegido por el editor.
    pub(super) msaa_samples: u32,
    /// Escala de SSAA activa (1 = sin supersampling). Redimensiona el G-buffer respecto al viewport
    /// y el `present` reduce esa imagen al tamaño nativo con filtrado bilineal.
    pub(super) ssaa_scale: f32,
    /// Pipelines forward por `(GbufferMask, samples)`, fuera de `pipe_handles`.
    pub(super) gbuffer_pipe_cache: HashMap<(GbufferMask, u32), GbufferPipeSet>,
    /// Máscara activa del G-buffer de pantalla (las sondas usan siempre `COLOR`).
    pub(super) gbuffer_mask: GbufferMask,
    /// Dummy 1×1 para descriptores de ranuras apagadas (RGBA8 / RGBA16F / RG16F).
    pub(super) dummy_rgba8: GpuImage,
    pub(super) dummy_rgba16f: GpuImage,
    pub(super) dummy_rg16f: GpuImage,
    /// `[depth_only, depth_only_skinned]` a 1×: rellenan `targets.depth` tras el pase MSAA.
    pub(super) depth_pipelines: [vk::Pipeline; 2],
    /// Pool GPU del sistema de partículas (buffers, pipelines y descriptores dedicados).
    pub(super) particle_pool: ParticlePool,
    /// Volúmenes de densidad/transmitancia que proyectan la sombra del humo y la niebla
    /// sobre las superficies opacas.
    pub(super) volumetric: VolumetricState,
    /// Módulos del forward, guardados para poder recrear los pipelines cuando cambia el tier.
    pub(super) forward_vert: vk::ShaderModule,
    pub(super) forward_frag: vk::ShaderModule,
    pub(super) skinned_vert: vk::ShaderModule,
    /// Triángulo full-screen + shader de fondo, para recrear el pipeline del cielo con las
    /// muestras activas.
    pub(super) full_vert: vk::ShaderModule,
    pub(super) sky_frag: vk::ShaderModule,
    pub(super) layout_full: vk::PipelineLayout,
    /// Layout dedicado de SSR. Se appenda al registro para no desplazar índices de RT/probes.
    pub(super) ssr_layout: vk::PipelineLayout,
    /// Layout dedicado del present (push de 64 B para los filtros de cámara).
    /// Se appenda al registro al final, tras SSR, sin desplazar ningún índice.
    pub(super) present_layout: vk::PipelineLayout,
}

/// Los sets se indexan por slot en vuelo (`FRAMES`). Un set único reescrito cada frame era
/// inseguro: `begin_frame` solo espera el fence de SU slot, así que el frame anterior podía estar
/// aún en vuelo mientras la CPU actualizaba el mismo set, y actualizar un set ya enlazado
/// invalida todo el command buffer (VVL: "destroyed or updated without UPDATE_AFTER_BIND").
/// `empty` queda compartido porque no se reescribe después de la inicialización.
#[derive(Clone, Copy)]
pub(in crate::engine3d::vulkan::frame) struct PresentedImage {
    pub image: vk::Image,
    pub extent: vk::Extent2D,
}

pub struct DescriptorSets {
    pub(super) scene: [vk::DescriptorSet; FRAMES],
    pub(super) albedo: [vk::DescriptorSet; FRAMES],
    /// Segundo juego con la MISMA layout que `albedo`, para el array 4K de modelos.
    pub(super) model_albedo: [vk::DescriptorSet; FRAMES],
    /// Tercer juego con la misma layout, para el array intermedio (2048).
    pub(super) mid_albedo: [vk::DescriptorSet; FRAMES],
    /// Arrays de los material maps (set 4 del forward): b0 = array estándar,
    /// b1 = array de modelos. Se enlazan los dos y el shader elige por mapa.
    pub(super) maps: [vk::DescriptorSet; FRAMES],
    /// Misma layout que `maps`, con el array intermedio en b1/b2.
    pub(super) mid_maps: [vk::DescriptorSet; FRAMES],
    pub(super) probe: [vk::DescriptorSet; FRAMES],
    pub(super) joints: [vk::DescriptorSet; FRAMES],
    pub(super) empty: vk::DescriptorSet,
    pub(super) gizmo: [vk::DescriptorSet; FRAMES],
    pub(super) hud: [vk::DescriptorSet; FRAMES],
    /// Un set por uso (0 = fondo, 1 = reflejos) y por slot: el trazado de fondo y el de reflejos
    /// no pueden compartir set aunque vayan en el mismo frame.
    pub(super) rt: [[vk::DescriptorSet; 2]; FRAMES],
    pub(super) bvh: [[vk::DescriptorSet; 2]; FRAMES],
    pub(super) taa: [vk::DescriptorSet; FRAMES],
    pub(super) ssr: [vk::DescriptorSet; FRAMES],
    pub(super) denoise: [vk::DescriptorSet; FRAMES],
    /// Un set DISTINTO por pasada extra de denoise: actualizar un set ya enlazado en el mismo
    /// command buffer invalida todo el buffer (VUID sin UPDATE_AFTER_BIND).
    pub(super) denoise_extra: [[vk::DescriptorSet; MAX_EXTRA_DENOISE_PASSES]; FRAMES],
    pub(super) composite: [vk::DescriptorSet; FRAMES],
    pub(super) present: [vk::DescriptorSet; FRAMES],
    /// Fondo trazado para el quad del cielo del pase MSAA (misma layout que `full`).
    pub(super) sky: [vk::DescriptorSet; FRAMES],
    /// UBO de cámara/cielo del triángulo `sky_bg` (un set por slot en vuelo).
    pub(super) sky_bg: [vk::DescriptorSet; FRAMES],
}

#[derive(Clone, Copy)]
pub struct Pipes {
    pub(super) forward: vk::Pipeline,
    pub(super) forward_blend: vk::Pipeline,
    pub(super) skinned: vk::Pipeline,
    pub(super) skinned_blend: vk::Pipeline,
    pub(super) shadow: vk::Pipeline,
    pub(super) shadow_skinned: vk::Pipeline,
    pub(super) gizmo: vk::Pipeline,
    pub(super) gizmo_lines: vk::Pipeline,
    pub(super) hud: vk::Pipeline,
    pub(super) taa: vk::Pipeline,
    pub(super) ssr: vk::Pipeline,
    pub(super) denoise: vk::Pipeline,
    pub(super) composite: vk::Pipeline,
    pub(super) present: vk::Pipeline,
    /// Quad del cielo del pase MSAA. Sin MSAA no se usa; se rellena con `present` para no dejar un
    /// pipeline nulo suelto en `Pipes`.
    pub(super) sky: vk::Pipeline,
}

impl Drop for FrameRenderer {
    fn drop(&mut self) {
        let device = self.gpu.device();
        unsafe {
            let _ = self.gpu.wait_idle();
            // The thumbnail frees its descriptor set from the pool: drop it before the pool.
            drop(self.thumbnail.take());
            let cache = std::mem::take(&mut self.gbuffer_pipe_cache);
            for pipes in cache.into_values() {
                pipes.destroy(device);
            }
            // Dummy 1×1 (RGBA8 / RGBA16F / RG16F): el GPU ya está idle. `GpuImage::drop`
            // destruye image/view/memory al caer los campos, justo después de este cuerpo.
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline, None);
            }
            for layout in self.layouts.drain(..) {
                device.destroy_pipeline_layout(layout, None);
            }
            for shader in self.shaders.drain(..) {
                device.destroy_shader_module(shader, None);
            }
            for sampler in self.samplers.drain(..) {
                device.destroy_sampler(sampler, None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            // Despues del pool: los sets del pool mueren con él, y los pipeline layouts (que
            // apuntan a estos layouts) ya se destruyeron arriba.
            self.set_layouts.destroy(device);
        }
    }
}

impl FrameRenderer {
    pub fn new(gpu: &SharedGpu, albedo: &GpuImage) -> Result<Self, VulkanError> {
        init::build_new(gpu, albedo, gpu.extent())
    }

    /// Offscreen renderer born at an explicit extent (agent snapshots), so it
    /// does not allocate window-sized targets first.
    pub fn new_for_extent(
        gpu: &SharedGpu,
        albedo: &GpuImage,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanError> {
        let mut renderer = init::build_new(gpu, albedo, extent)?;
        renderer.offscreen = true;
        Ok(renderer)
    }

    /// El fondo (raygen/mode 0) SIEMPRE se traza al extent completo: el preset RTX solo
    /// reduce el pase de reflejos (mode 1). Reducir el fondo partía el cielo por la mitad.
    pub fn rt_pass_extent(&self, use_rt_scale: bool) -> vk::Extent2D {
        if use_rt_scale {
            self.rt_extent()
        } else {
            self.targets.extent
        }
    }

    /// Extent del target SSR según la resolución del tier SSR.
    pub fn ssr_extent(&self) -> vk::Extent2D {
        let base = self.targets.extent;
        let scale = self.ssr_scale.clamp(0.1, 1.0);
        vk::Extent2D {
            width: ((base.width as f32) * scale).round().max(1.0) as u32,
            height: ((base.height as f32) * scale).round().max(1.0) as u32,
        }
    }

    /// Extent del target de reflejos RT según la resolución del tier RTX.
    pub fn rt_extent(&self) -> vk::Extent2D {
        let base = self.targets.extent;
        let scale = self.rt_scale.clamp(0.1, 1.0);
        vk::Extent2D {
            width: ((base.width as f32) * scale).round().max(1.0) as u32,
            height: ((base.height as f32) * scale).round().max(1.0) as u32,
        }
    }

    pub fn record(
        &mut self,
        frame: &FrameTarget,
        input: &FrameInput<'_>,
    ) -> Result<(), VulkanError> {
        record::record_frame(self, frame, input)
    }
}

impl FrameRenderer {
    /// Invalida el historial temporal tras cargar una escena o cambiar de escena.
    pub fn reset_taa_history(&mut self) {
        self.taa_history_valid = false;
        self.volumetric.reset();
    }

    /// Transita la imagen del swapchain a `PRESENT_SRC_KHR`.
    ///
    /// La llama el host standalone tras `record`. En ventana única el editor graba egui
    /// encima de la misma imagen y hace la transición al final de su propio pase.
    pub fn finish_present(&self, frame: &FrameTarget) {
        crate::engine3d::vulkan::gpu::cmd_image_barrier(
            self.gpu.device(),
            frame.command,
            frame.color_image,
            vk::ImageAspectFlags::COLOR,
            1,
            1,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::PRESENT_SRC_KHR,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::AccessFlags::empty(),
        );
    }
}

impl FrameRenderer {
    /// Enlaza la textura 3D de transmitancia en el set de escena de todos los slots, para
    /// que el forward proyecte la sombra del humo/niebla sobre superficies opacas.
    pub fn rewrite_scene_volume_descriptors(
        &mut self,
        sampler: vk::Sampler,
        light_views: [vk::ImageView; FRAMES],
        ubos: [vk::Buffer; FRAMES],
    ) -> Result<(), VulkanError> {
        for slot in 0..FRAMES {
            write_combined(
                self.gpu.device(),
                self.sets.scene[slot],
                2,
                light_views[slot],
                sampler,
                vk::ImageLayout::GENERAL,
            )?;
            let info = vk::DescriptorBufferInfo {
                buffer: ubos[slot],
                offset: 0,
                range: vk::WHOLE_SIZE,
            };
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.sets.scene[slot])
                .dst_binding(3)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .buffer_info(std::slice::from_ref(&info));
            unsafe { self.gpu.device().update_descriptor_sets(&[write], &[]) };
        }
        Ok(())
    }

    pub fn sampled_normal(&self) -> vk::ImageView {
        self.targets
            .normal
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba8.view)
    }

    pub fn sampled_albedo(&self) -> vk::ImageView {
        self.targets
            .albedo_out
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba8.view)
    }

    pub fn sampled_world(&self) -> vk::ImageView {
        self.targets
            .world
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba16f.view)
    }

    pub fn sampled_velocity(&self) -> vk::ImageView {
        self.targets
            .velocity
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rg16f.view)
    }

    /// Enlaza los arrays de texturas en TODOS los slots en vuelo. Es el ÚNICO punto de
    /// escritura de `sets.albedo`, `sets.model_albedo`, `sets.mid_albedo` y del set 4
    /// (`maps`/`mid_maps`), así que sus bindings no pueden desincronizarse: b0 es siempre
    /// el array estándar, b1 el de modelos y b2 el de normales cuando existen (si no, el
    /// estándar). El estándar se recrea en cada crecimiento del array y los de bloques
    /// pueden pasar de `Some` a `None`; reenlazar todos a la vez evita que un binding
    /// conserve la vista de una imagen ya destruida.
    pub fn rebind_texture_arrays(
        &self,
        albedo: &GpuImage,
        model_albedo: Option<&GpuImage>,
        normal_maps: Option<&GpuImage>,
        mid_model_albedo: Option<&GpuImage>,
        mid_normal_maps: Option<&GpuImage>,
    ) -> Result<(), VulkanError> {
        let bindings = texture_array_bindings(
            albedo.view,
            model_albedo.map(|image| image.view),
            normal_maps.map(|image| image.view),
            mid_model_albedo.map(|image| image.view),
            mid_normal_maps.map(|image| image.view),
        );
        let device = self.gpu.device();
        // Descriptor sets of ALL slots are rewritten: wait for in-flight frames to finish
        // (and any pending thumbnail, which uses slot 0's sets). The offscreen renderer
        // has no work in flight when its caller starts a capture.
        if !self.offscreen {
            self.gpu.wait_idle().map_err(|error| {
                vk_error(
                    "esperar a la GPU antes de reenlazar los arrays de texturas",
                    error,
                )
            })?;
        }
        for slot in 0..FRAMES {
            // b0 del set de albedo: array estándar.
            write_combined(
                device,
                self.sets.albedo[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b0 del set 4K: array de modelos si existe; si no, el estándar.
            write_combined(
                device,
                self.sets.model_albedo[slot],
                0,
                bindings.model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b0 del set intermedio: array 2K si existe; si no, el de modelos.
            write_combined(
                device,
                self.sets.mid_albedo[slot],
                0,
                bindings.mid_model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 (material maps): b0 = array estándar, b1 = array de modelos o el
            // estándar. El índice de b1 viene de `v_material_maps`, no del set de albedo.
            write_combined(
                device,
                self.sets.maps[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.maps[slot],
                1,
                bindings.model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b2 = array de normales (BC5) o el estándar mientras no exista.
            write_combined(
                device,
                self.sets.maps[slot],
                2,
                bindings.normal,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 intermedio: mismos bindings con los arrays de 2048. El shader
            // no distingue: el set decide el array de cada componente.
            write_combined(
                device,
                self.sets.mid_maps[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.mid_maps[slot],
                1,
                bindings.mid_model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.mid_maps[slot],
                2,
                bindings.mid_normal,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
        }
        Ok(())
    }
}

/// Imagen que alimenta cada binding del set 4: `standard` es el array estándar
/// (b0), `model` el de modelos (b1) y `normal` el de normales BC5 (b2). Sin array
/// de modelos/normales, esos bindings repiten el estándar para no quedar huérfanos.
/// `mid_model`/`mid_normal` son los arrays intermedios (2048) del set 4 alternativo.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TextureArrayBindings<T> {
    pub(crate) standard: T,
    pub(crate) model: T,
    pub(crate) normal: T,
    pub(crate) mid_model: T,
    pub(crate) mid_normal: T,
}

/// Decisión pura (fuera de Vulkan) de qué imagen va a cada binding. `model_albedo` y
/// `normal_maps` salen siempre de `FrameInput`: los campos de imagen del renderer
/// arrancan en el array estándar como centinela y no distinguen "no hay array" de "hay uno".
pub(crate) fn texture_array_bindings<T: Copy>(
    albedo: T,
    model_albedo: Option<T>,
    normal_maps: Option<T>,
    mid_model_albedo: Option<T>,
    mid_normal_maps: Option<T>,
) -> TextureArrayBindings<T> {
    let model = model_albedo.unwrap_or(albedo);
    let normal = normal_maps.unwrap_or(albedo);
    TextureArrayBindings {
        standard: albedo,
        model,
        normal,
        mid_model: mid_model_albedo.unwrap_or(model),
        mid_normal: mid_normal_maps.unwrap_or(normal),
    }
}
