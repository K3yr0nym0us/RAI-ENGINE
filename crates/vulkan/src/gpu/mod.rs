// Las funciones `unsafe fn` de este archivo son el límite de seguridad del FFI de Vulkan.
// Cada llamada a ash es `unsafe` por contrato del crate; anidar un bloque por llamada no
// estrecha el invariante (Entry vive más que Instance, e Instance más que Device).
#![allow(unsafe_op_in_unsafe_fn)]

//! Contexto Vulkan compartido (Ash): instancia, adapter, device, superficie y swapchain.
//!
//! `ash` no libera `Instance` ni `Device` en `Drop`: el driver ata la vida de cada objeto
//! al padre (buffer → device → instance → entry). Por eso este módulo usa `unsafe` de FFI
//! y destruye en orden explícito. No hay un wrapper safe que exprese ese grafo.

use std::ffi::CStr;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ash::vk;
pub use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{
    Allocation, AllocationCreateDesc, AllocationScheme, Allocator, AllocatorCreateDesc,
};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use super::error::{VulkanError, vk_error};
use super::select::{
    RT_DEVICE_EXTENSIONS, hw_rt_supported, missing_extensions, pick_present_mode,
    pick_surface_format,
};

/// Número de frames que el núcleo mantiene en vuelo. Los consumidores necesitan un juego de
/// recursos por slot (uniformes, instancias); exponerlo evita que cada motor duplique el `2`.
pub const FRAMES_IN_FLIGHT: usize = 2;

static VALIDATION_WARNINGS: AtomicUsize = AtomicUsize::new(0);
static VALIDATION_ERRORS: AtomicUsize = AtomicUsize::new(0);

/// Mensajes de `VK_EXT_debug_utils` contados desde el último reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ValidationStats {
    pub warnings: usize,
    pub errors: usize,
}

/// Contadores actuales de la validación (solo si está activa).
#[must_use]
pub fn validation_stats() -> ValidationStats {
    ValidationStats {
        warnings: VALIDATION_WARNINGS.load(Ordering::Relaxed),
        errors: VALIDATION_ERRORS.load(Ordering::Relaxed),
    }
}

/// Reinicia los contadores (el editor lo hace al empezar a jugar).
pub fn reset_validation_stats() {
    VALIDATION_WARNINGS.store(0, Ordering::Relaxed);
    VALIDATION_ERRORS.store(0, Ordering::Relaxed);
}

/// Nombre de la capa de validación de Khronos (Vulkan SDK).
const VALIDATION_LAYER_NAME: &str = "VK_LAYER_KHRONOS_validation";
const VALIDATION_LAYER: &std::ffi::CStr = c"VK_LAYER_KHRONOS_validation";

pub struct RtProperties {
    pub shader_group_handle_size: u32,
    pub shader_group_handle_alignment: u32,
    pub shader_group_base_alignment: u32,
    pub min_scratch_alignment: u32,
}

struct GpuInner {
    /// Mantiene viva la librería de Vulkan durante toda la vida de `Instance`/`Device`.
    entry: ash::Entry,
    instance: ash::Instance,
    surface_loader: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    /// Cache de pipelines compartida por los motores 2D y 3D sobre este device.
    pipeline_cache: vk::PipelineCache,
    queue: Mutex<vk::Queue>,
    queue_family: u32,
    hw_rt: bool,
    /// El adaptador ejecuta Vulkan en CPU (p. ej. `llvmpipe`), aunque exponga APIs de GPU.
    software_adapter: bool,
    /// `multiview` de Vulkan 1.1 (obligatorio desde 1.1, consultado por si acaso).
    multiview: bool,
    driver: FrameDriver,
    /// Se suelta a mano en `Drop`, antes de `destroy_device`.
    allocator: ManuallyDrop<Mutex<Allocator>>,
    command_pool: vk::CommandPool,
    /// Pool exclusivo de `one_shot`, para que el hilo de carga del motor y el frame de
    /// espera del editor no compartan el mismo command pool.
    one_shot_pool: vk::CommandPool,
    one_shot_lock: Mutex<()>,
    /// Fence y command buffer reutilizados por `one_shot`; su uso está serializado por `one_shot_lock`.
    one_shot_fence: vk::Fence,
    one_shot_command: vk::CommandBuffer,
    /// Recursos cuyo handle se soltó mientras podían seguir referenciados por frames en vuelo.
    retire: Mutex<RetirementQueue<RetiredResource>>,
    /// Fences por stream/slot para sondear streams secundarios inactivos y no
    /// retener VRAM cuando dejaron de redibujar (los handles son válidos mientras
    /// el stream esté registrado; el unregister ocurre antes de destruir el driver).
    stream_fences: Mutex<std::collections::BTreeMap<FrameStreamId, [vk::Fence; FRAMES_IN_FLIGHT]>>,
    accel: Option<ash::khr::acceleration_structure::Device>,
    rt_pipeline: Option<ash::khr::ray_tracing_pipeline::Device>,
    rt_props: Option<RtProperties>,
    /// Cargador y messenger de `VK_EXT_debug_utils` (solo con la validación pedida al crear la instancia).
    debug_utils: Option<ash::ext::debug_utils::Instance>,
    messenger: Option<vk::DebugUtilsMessengerEXT>,
    /// Límites del adaptador: deciden el MSAA real y el tamaño máximo de imágenes.
    limits: vk::PhysicalDeviceLimits,
}

impl GpuInner {
    pub(super) fn lock_queue(&self) -> std::sync::MutexGuard<'_, vk::Queue> {
        self.queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub(super) fn note_frame_boundary(&self, stream: FrameStreamId, slot: usize) {
        let ready = {
            let mut retire = self
                .retire
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            retire.note_frame_boundary(stream, slot);
            // Poll idle secondary streams whose fences signaled but never went
            // through begin_frame again (e.g. a modal that stopped redrawing).
            // We only observe state (get_fence_status, non-blocking) and only mark
            // slots still flagged in_flight to avoid double-counting.
            let in_flight = retire.in_flight_slots();
            if !in_flight.is_empty() {
                let fences = self
                    .stream_fences
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                for (polled_stream, polled_slot) in in_flight {
                    if polled_stream == stream && polled_slot == slot {
                        continue;
                    }
                    let Some(stream_fences) = fences.get(&polled_stream) else {
                        continue;
                    };
                    let Some(&fence) = stream_fences.get(polled_slot) else {
                        continue;
                    };
                    // SAFETY: fence handle belongs to a registered FrameDriver.
                    // PresentTarget unregisters before destroying its driver/fences,
                    // and unregister takes the same locks, so the handle is valid here.
                    let signaled = unsafe { self.device.get_fence_status(fence) } == Ok(true);
                    if signaled {
                        retire.note_frame_boundary_if_in_flight(polled_stream, polled_slot);
                    }
                }
            }
            retire.take_ready()
        };
        destroy_retired_resources(&self.device, &self.allocator, ready);
    }

    pub(super) fn note_frame_submitted(&self, stream: FrameStreamId, slot: usize) {
        self.retire
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .note_submitted(stream, slot);
    }

    pub(super) fn note_frame_submit_failed(&self, stream: FrameStreamId, slot: usize) {
        self.retire
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .note_submit_failed(stream, slot);
    }

    pub(super) fn flush_retired_after_idle(&self) {
        let ready = {
            let mut retire = self
                .retire
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            retire.drain_after_idle()
        };
        destroy_retired_resources(&self.device, &self.allocator, ready);
    }
}

impl Drop for GpuInner {
    fn drop(&mut self) {
        // FFI: destruir hijos antes que el device, y el device antes que la instance.
        unsafe {
            let _ = self.device.device_wait_idle();
            let retired = self
                .retire
                .get_mut()
                .unwrap_or_else(|poison| poison.into_inner())
                .drain_after_idle();
            destroy_retired_resources(&self.device, &self.allocator, retired);
            self.driver.destroy(&self.device);
            self.device.destroy_fence(self.one_shot_fence, None);
            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_command_pool(self.one_shot_pool, None);
            // El allocator libera los bloques de memoria con el device todavía vivo.
            ManuallyDrop::drop(&mut self.allocator);
            self.device
                .destroy_pipeline_cache(self.pipeline_cache, None);
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            if let (Some(loader), Some(messenger)) = (self.debug_utils.as_ref(), self.messenger) {
                loader.destroy_debug_utils_messenger(messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// Device Vulkan compartido por mallas, texturas y el frame.
///
/// Cada recurso guarda un `Arc` para que el device no se destruya antes que sus buffers.
#[derive(Clone)]
pub struct SharedGpu {
    inner: Arc<GpuInner>,
}

/// Qué le pide al adaptador el motor que crea el contexto.
///
/// El núcleo es el mismo para los dos motores; lo único que cambia son las capacidades que cada uno
/// necesita. Con `ray_tracing = false` no se solicitan las extensiones `VK_KHR_*` de trazado (el 3D
/// las pide **todo-o-nada** y cae al BVH si falta alguna) ni se exige `buffer device address`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VulkanOptions {
    /// Pedir RT (`acceleration_structure`, `ray_tracing_pipeline`, `deferred_host_operations`),
    /// `shader_int64` y `buffer_device_address`. Lo usa el 3D; el 2D lo deja en `false`.
    pub ray_tracing: bool,
    /// Activar `imageCubeArray`: las sondas de reflejo del 3D muestrean un `samplerCubeArray`.
    pub image_cube_array: bool,
    /// Fuerza la capa de validación (`None` = perfil de build: debug sí, release no).
    /// Los hosts pasan `Some(persistencia del check)`. Solo se aplica al crear la
    /// `VkInstance`; cambiarla exige reiniciar el host.
    pub validation: Option<bool>,
}

impl VulkanOptions {
    /// Opciones del motor 3D: trazado por hardware con fallback BVH y sondas en cubemap array.
    pub const fn three_d() -> Self {
        Self {
            ray_tracing: true,
            image_cube_array: true,
            validation: None,
        }
    }
}

mod context;
mod frame;
mod frame_driver;
mod helpers;
mod memory;
mod present;
mod retire;
mod swapchain;
mod sync;

pub use self::frame::{FrameAcquire, FrameTarget};
use self::frame_driver::FrameDriver;
pub use self::helpers::{
    GraphicsPipelineDesc, alloc_set, alpha_blend_attachment, binding, compare_sampler,
    create_graphics_pipeline, linear_sampler, material_sampler, nearest_sampler, pipeline_layout,
    pipeline_layout_stages, sampler, set_layout, shader, vertex_attribute, vertex_binding,
    write_acceleration, write_combined, write_storage, write_storage_image, write_uniform,
};
use self::memory::pick_sample_count;
pub use self::memory::{GpuBuffer, GpuImage};
pub use self::present::PresentTarget;
use self::retire::{
    FrameStreamId, MAIN_STREAM, RetiredResource, RetirementQueue, destroy_retired_resources,
};
pub use self::sync::{
    BarrierScope, access_flags2, buffer_memory_barrier2, image_memory_barrier2,
    pipeline_stage_flags2,
};

impl SharedGpu {
    pub fn hw_rt(&self) -> bool {
        self.inner.hw_rt
    }

    /// `true` si Vulkan se ejecuta en CPU en lugar de una GPU física.
    pub fn is_software_adapter(&self) -> bool {
        self.inner.software_adapter
    }

    /// Límite de dimensión 2D de texturas del adaptador (para recortar tamaños de shadow map).
    pub fn max_image_dimension(&self) -> u32 {
        self.inner.limits.max_image_dimension2_d.max(2048)
    }

    /// Anisotropía máxima que admite el adaptador (`maxSamplerAnisotropy`).
    /// El device ya habilita la feature `samplerAnisotropy` sin condición
    /// (ver `gpu/context.rs`), así que el sampler solo debe capar aquí.
    pub fn max_sampler_anisotropy(&self) -> f32 {
        self.inner.limits.max_sampler_anisotropy
    }

    /// Muestras de color admitidas como adjunto, como máximo `desired`.
    pub fn max_color_samples(&self, desired: u32) -> u32 {
        pick_sample_count(self.inner.limits.framebuffer_color_sample_counts, desired)
    }

    /// Muestras de profundidad admitidas como adjunto, como máximo `desired`.
    pub fn max_depth_samples(&self, desired: u32) -> u32 {
        pick_sample_count(self.inner.limits.framebuffer_depth_sample_counts, desired)
    }

    /// Muestras efectivas para el G-buffer: lo que el adaptador admite a la vez como adjunto de
    /// color Y de profundidad. Si la intersección no llega a 2× devuelve 1 y el renderer trabaja
    /// sin multisampling, en vez de crear pipelines inválidos.
    pub fn max_gbuffer_samples(&self, desired: u32) -> u32 {
        let both = self.inner.limits.framebuffer_color_sample_counts
            & self.inner.limits.framebuffer_depth_sample_counts;
        pick_sample_count(both, desired)
    }

    /// Techo de multisampling del adaptador para el G-buffer, sin capar por tier. Sirve para decir
    /// por qué un tier Ultra 8× acabó en 4× en vez de dejar al usuario sin pistas.
    pub fn gbuffer_sample_ceiling(&self) -> u32 {
        let both = self.inner.limits.framebuffer_color_sample_counts
            & self.inner.limits.framebuffer_depth_sample_counts;
        pick_sample_count(both, 64)
    }

    pub fn rt_properties(&self) -> Option<&RtProperties> {
        self.inner.rt_props.as_ref()
    }

    pub fn device(&self) -> &ash::Device {
        &self.inner.device
    }

    /// Cache de pipelines única por device: la comparten todos los motores y todos los tiers.
    pub fn pipeline_cache(&self) -> vk::PipelineCache {
        self.inner.pipeline_cache
    }

    /// Recursos del submit síncrono: `one_shot_lock` garantiza que solo un hilo los use a la vez.
    pub(super) fn one_shot_resources(&self) -> (vk::Fence, vk::CommandBuffer) {
        (self.inner.one_shot_fence, self.inner.one_shot_command)
    }

    /// Enqueues a dropped resource for destruction at a safe frame boundary.
    pub(super) fn retire_resource(&self, resource: RetiredResource) {
        self.inner
            .retire
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .retire(resource);
    }

    /// Registers a secondary frame stream (`PresentTarget`) and its per-slot
    /// fences so idle streams can be polled for completion.
    pub(super) fn register_frame_stream(
        &self,
        fences: [vk::Fence; FRAMES_IN_FLIGHT],
    ) -> FrameStreamId {
        let mut retire = self
            .inner
            .retire
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let id = retire.register_stream();
        self.inner
            .stream_fences
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(id, fences);
        id
    }

    pub(super) fn unregister_frame_stream(&self, stream: FrameStreamId) {
        // Lock order: retire -> stream_fences (matches note_frame_boundary).
        let mut retire = self
            .inner
            .retire
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        self.inner
            .stream_fences
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&stream);
        retire.unregister_stream(stream);
    }

    /// Drains retired resources after a successful `device_wait_idle`.
    pub(super) fn flush_retired_after_idle(&self) {
        self.inner.flush_retired_after_idle();
    }

    /// Soporte de multiview: si es `false`, la captura de sondas usa seis pases.
    pub fn multiview(&self) -> bool {
        self.inner.multiview
    }

    /// Instancia Vulkan, necesaria para crear el renderer de egui sobre este mismo device.
    pub fn instance(&self) -> &ash::Instance {
        &self.inner.instance
    }

    /// Loader de Vulkan (biblioteca nativa). Hace falta para crear superficies extra
    /// (ventanas nativas secundarias) sobre el mismo device.
    pub fn entry(&self) -> &ash::Entry {
        &self.inner.entry
    }

    pub fn physical_device(&self) -> vk::PhysicalDevice {
        self.inner.physical
    }

    /// Cola gráfica/de presentación que usan los motores y el editor.
    pub fn queue(&self) -> vk::Queue {
        *self
            .inner
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn queue_family_index(&self) -> u32 {
        self.inner.queue_family
    }

    pub fn accel(&self) -> Option<&ash::khr::acceleration_structure::Device> {
        self.inner.accel.as_ref()
    }

    pub fn rt_pipeline(&self) -> Option<&ash::khr::ray_tracing_pipeline::Device> {
        self.inner.rt_pipeline.as_ref()
    }
}

/// Barrera de imagen. `pub` porque el renderer de cada motor la llama para transitar layouts
/// fuera del ciclo normal de recursos (adjunto ↔ lectura en los pases).
pub fn cmd_image_barrier(
    device: &ash::Device,
    command: vk::CommandBuffer,
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
    mips: u32,
    layers: u32,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) {
    let barrier = image_barrier2(
        image, aspect, mips, layers, old_layout, new_layout, src_stage, dst_stage, src_access,
        dst_access,
    );
    let barriers = [barrier];
    let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
    unsafe {
        device.cmd_pipeline_barrier2(command, &dependency);
    }
}

/// Barrera2 equivalente a la clásica de `cmd_image_barrier`. Se extrae para poder
/// comprobar layouts, etapas y accesos sin necesidad de un device.
fn image_barrier2(
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
    mips: u32,
    layers: u32,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) -> vk::ImageMemoryBarrier2<'static> {
    image_memory_barrier2(
        image,
        vk::ImageSubresourceRange {
            aspect_mask: aspect,
            base_mip_level: 0,
            level_count: mips.max(1),
            base_array_layer: 0,
            layer_count: layers.max(1),
        },
        old_layout,
        new_layout,
        src_stage,
        dst_stage,
        src_access,
        dst_access,
    )
}

#[cfg(test)]
mod tests {
    use super::pick_sample_count;
    use ash::vk;

    fn all_samples() -> vk::SampleCountFlags {
        vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4
            | vk::SampleCountFlags::TYPE_8
    }

    #[test]
    fn pick_sample_count_never_exceeds_desired() {
        let supported = all_samples();
        assert_eq!(pick_sample_count(supported, 8), 8);
        assert_eq!(pick_sample_count(supported, 6), 4);
        assert_eq!(pick_sample_count(supported, 3), 2);
        assert_eq!(pick_sample_count(supported, 1), 1);
    }

    #[test]
    fn pick_sample_count_falls_back_to_supported_level() {
        let supported = vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4;
        assert_eq!(pick_sample_count(supported, 8), 4);
        assert_eq!(pick_sample_count(supported, 2), 1);
    }

    #[test]
    fn pick_sample_count_without_msaa_support_returns_one() {
        assert_eq!(pick_sample_count(vk::SampleCountFlags::empty(), 8), 1);
    }

    #[test]
    fn cmd_image_barrier2_preserves_layouts_and_access() {
        let barrier = super::image_barrier2(
            vk::Image::null(),
            vk::ImageAspectFlags::COLOR,
            2,
            3,
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::SHADER_WRITE,
            vk::AccessFlags::TRANSFER_READ,
        );
        assert!(barrier.old_layout == vk::ImageLayout::GENERAL);
        assert!(barrier.new_layout == vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
        assert_eq!(
            barrier.src_stage_mask,
            vk::PipelineStageFlags2::ALL_COMMANDS
        );
        assert_eq!(barrier.dst_stage_mask, vk::PipelineStageFlags2::TRANSFER);
        assert_eq!(barrier.src_access_mask, vk::AccessFlags2::SHADER_WRITE);
        assert_eq!(barrier.dst_access_mask, vk::AccessFlags2::TRANSFER_READ);
        assert!(barrier.subresource_range.aspect_mask == vk::ImageAspectFlags::COLOR);
        assert_eq!(barrier.subresource_range.base_mip_level, 0);
        assert_eq!(barrier.subresource_range.level_count, 2);
        assert_eq!(barrier.subresource_range.base_array_layer, 0);
        assert_eq!(barrier.subresource_range.layer_count, 3);
        assert_eq!(barrier.src_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
        assert_eq!(barrier.dst_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
    }
}
