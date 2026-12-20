//! Pool GPU del sistema de partículas (F1: fuego).
//!
//! Responsabilidades:
//! - Buffers por emisor: ping-pong de partículas (GpuOnly), contadores de lista viva,
//!   UBO de `EmitterParams` por slot en vuelo y buffer indirecto (draw + dispatch).
//! - Pipeline de cómputo `spawn_sim.comp` (spawn + integración) y `build_indirect.comp`
//!   (contador → draw/dispatch indirectos, GPU-driven puro).
//! - Pipeline gráfico de billboards (aditivo / alpha) y acumulador WBOIT con resolve.
//! - Pool de descriptores DEDICADO (decisión del plan): los sets de partículas no
//!   comparten presupuesto con los del renderer.
//!
//! Sincronización (todas con `cmd_pipeline_barrier2` / Synchronization2):
//! 1. `vkCmdFillBuffer` del contador de salida + barrera `TRANSFER_WRITE -> COMPUTE`.
//! 2. Barrera compute previo -> compute (buffers de lectura + indirecto).
//! 3. `dispatch_indirect` de `spawn_sim`.
//! 4. Barrera compute -> compute para `build_indirect`.
//! 5. Barrera compute -> vértice/fragmento + `DRAW_INDIRECT` (Compute -> Graphics).
//!
//! Ping-pong (precisión 1 del plan): el rol A/B lo marca `read_is_a` que llega en el
//! `ParticleBatch` y viene del `sim_step` PROPIO del emisor; los descriptores A/B nunca
//! se reescriben por frame. El contador de SALIDA (el opuesto al de lectura) se reinicia
//! a 0 con fill cada frame antes de simular (precisión 2 del plan).

use std::collections::HashMap;

use ash::vk;
use bytemuck::bytes_of;

use crate::engine3d::particles::{EmitterParams, MIN_PARTICLES, PushBuild, PushDraw, PushSim};

use super::volumetric::PushSplat;

use super::*;

/// Tamaño de `Particle` (GLSL: 4 × vec4).
const PARTICLE_SIZE: u64 = 64;
/// Layout del buffer indirecto: draw (16 B) + dispatch (12 B).
const INDIRECT_SIZE: u64 = 28;
/// Offset del `VkDispatchIndirectCommand` dentro del buffer indirecto.
const INDIRECT_DISPATCH_OFFSET: u64 = 16;
/// Frames sin ver un emisor antes de mandarlo a reciclaje.
const PRUNE_AFTER_FRAMES: u64 = 300;
const PRUNE_INTERVAL: u64 = 300;
/// Pools reciclados que se conservan para reutilizar (evita churn de Vulkan).
const MAX_RECYCLED: usize = 8;
/// Máximo de sets que el pool dedicado entregará (2 slots × emisores concurrentes).
const MAX_SETS: u32 = 64;
/// Suavidad por defecto del desvanecimiento soft-particle (m): solo se usa
/// si un lote llega con `softness = 0` (los presets siempre fijan >0; la
/// niebla fija 2,0 m vía `EmitterConfig::softness`).
const SOFTNESS_M: f32 = 0.4;

pub struct ParticlePool {
    gpu: SharedGpu,
    set_layout: vk::DescriptorSetLayout,
    /// Layout del resolve WBOIT (3 samplers); se destruye junto al pool.
    resolve_set_layout: vk::DescriptorSetLayout,
    /// Pool de descriptores dedicado a partículas (decisión del plan).
    pool: vk::DescriptorPool,
    /// Splat de densidad volumétrica (F7): esparce partículas en la rejilla 3D.
    volumetric_splat_pipeline: vk::Pipeline,
    volumetric_splat_layout: vk::PipelineLayout,
    sim_pipeline: vk::Pipeline,
    build_pipeline: vk::Pipeline,
    draw_pipeline: vk::Pipeline,
    /// Variante con blending alpha estándar (lluvia/nieve, F2); el fuego usa el aditivo.
    draw_alpha_pipeline: vk::Pipeline,
    /// Acumulador WBOIT (humo/niebla, F3): 2 adjuntos con blending distinto por adjunto.
    wboit_pipeline: vk::Pipeline,
    /// Resolve WBOIT (fullscreen triangle): escena·revealage + color ponderado.
    resolve_pipeline: vk::Pipeline,
    /// Layout del resolve (set de 3 samplers, sin push constants).
    resolve_layout: vk::PipelineLayout,
    /// Sets del resolve por slot en vuelo (escena + accum + reveal).
    resolve_sets: [vk::DescriptorSet; 2],
    /// Sampler clamp lineal propio para muestrear la depth (soft particles).
    depth_sampler: vk::Sampler,
    /// Vista de `targets.depth` enlazada en binding 6; se reescribe al recrear targets.
    depth_view: vk::ImageView,
    /// Parámetros del volumen (binding 8) y rejilla atómica de densidad (binding 9) que
    /// el splat necesita. La textura de transmitancia se publica en el set de escena.
    volume_ubos: [vk::Buffer; FRAMES],
    atomic_views: [vk::ImageView; FRAMES],
    sim_layout: vk::PipelineLayout,
    build_layout: vk::PipelineLayout,
    draw_layout: vk::PipelineLayout,
    /// Registro de pipelines/layouts/shaders propios; `Drop` los destruye sin tocar los
    /// del renderer (que indexa por posición y no admite inserciones intermedias).
    shaders: Vec<vk::ShaderModule>,
    pipelines: Vec<vk::Pipeline>,
    layouts: Vec<vk::PipelineLayout>,
    /// Emisores activos por id.
    active: HashMap<u64, EmitterGpu>,
    /// Emisores ausentes listos para reutilizar (mismo presupuesto o mayor).
    recycled: Vec<EmitterGpu>,
    frames: u64,
}

struct EmitterGpu {
    capacity: u32,
    part_a: GpuBuffer,
    part_b: GpuBuffer,
    cnt_a: GpuBuffer,
    cnt_b: GpuBuffer,
    /// UBO de `EmitterParams` por slot en vuelo (mismo patrón que `scene_ubo`).
    params: [GpuBuffer; 2],
    /// `[draw indirect 16 B | dispatch indirect 12 B]`, escrito por `build_indirect.comp`.
    indirect: GpuBuffer,
    sets: [vk::DescriptorSet; 2],
    seen: u64,
}

fn initial_indirect_bytes() -> Vec<u8> {
    // Draw: 6 vértices, 0 instancias (no-op hasta que el primer build_indirect escriba).
    // Dispatch: 8 grupos (512 hilos) de kickstart. 1 grupo solo cubre 64 spawns,
    // así que el primer frame tiene margen para cualquier emisor nuevo.
    let words = [6u32, 0, 0, 0, 8, 1, 1];
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

impl EmitterGpu {
    fn create(
        gpu: &SharedGpu,
        capacity: u32,
        pool: vk::DescriptorPool,
        set_layout: vk::DescriptorSetLayout,
        depth_view: vk::ImageView,
        depth_sampler: vk::Sampler,
        volume_ubos: [vk::Buffer; FRAMES],
        atomic_views: [vk::ImageView; FRAMES],
    ) -> Result<Self, VulkanError> {
        let device = gpu.device();
        let size = capacity as u64 * PARTICLE_SIZE;
        let particles_usage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let part_a = gpu.create_buffer(
            size,
            particles_usage,
            MemoryLocation::GpuOnly,
            "particles-a",
        )?;
        let part_b = gpu.create_buffer(
            size,
            particles_usage,
            MemoryLocation::GpuOnly,
            "particles-b",
        )?;
        // Contadores: minúsculos y host-visibles para que la CPU los ponga a 0 al crear/reciclar;
        // el reset por frame lo hace `cmd_fill_buffer` (precisión 2).
        let counter_usage =
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST;
        let cnt_a = gpu.create_buffer(
            4,
            counter_usage,
            MemoryLocation::CpuToGpu,
            "particles-cnt-a",
        )?;
        let cnt_b = gpu.create_buffer(
            4,
            counter_usage,
            MemoryLocation::CpuToGpu,
            "particles-cnt-b",
        )?;
        let params = [
            gpu.create_buffer(
                std::mem::size_of::<EmitterParams>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                MemoryLocation::CpuToGpu,
                "particles-params-0",
            )?,
            gpu.create_buffer(
                std::mem::size_of::<EmitterParams>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                MemoryLocation::CpuToGpu,
                "particles-params-1",
            )?,
        ];
        let indirect = gpu.create_buffer(
            INDIRECT_SIZE,
            vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::INDIRECT_BUFFER
                | vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::CpuToGpu,
            "particles-indirect",
        )?;
        let sets = [
            alloc_set(device, pool, set_layout)?,
            alloc_set(device, pool, set_layout)?,
        ];
        let mut entry = Self {
            capacity,
            part_a,
            part_b,
            cnt_a,
            cnt_b,
            params,
            indirect,
            sets,
            seen: 0,
        };
        entry.reset_host_state()?;
        entry.write_sets(device, depth_view, depth_sampler, volume_ubos, atomic_views)?;
        Ok(entry)
    }

    /// Estado CPU del arranque: contadores a 0 e indirecto en su valor semilla.
    ///
    /// Lo invoca el engine con `ParticleBatch::reset` (F6) cuando un emisor reutiliza
    /// un id con partículas viejas: el clima nuevo arranca vacío sin esperar la muerte
    /// natural de las partículas anteriores.
    fn reset_host_state(&mut self) -> Result<(), VulkanError> {
        self.cnt_a.write(0, &[0, 0, 0, 0])?;
        self.cnt_b.write(0, &[0, 0, 0, 0])?;
        self.indirect.write(0, &initial_indirect_bytes())?;
        Ok(())
    }

    /// Enlaza los buffers fijos en ambos slots. Solo se llama al crear o tras recrear
    /// por crecimiento (con GPU ociosa): los descriptores nunca se reescriben por frame.
    fn write_sets(
        &self,
        device: &ash::Device,
        depth_view: vk::ImageView,
        depth_sampler: vk::Sampler,
        volume_ubos: [vk::Buffer; FRAMES],
        atomic_views: [vk::ImageView; FRAMES],
    ) -> Result<(), VulkanError> {
        for slot in 0..2 {
            write_uniform(device, self.sets[slot], 0, &self.params[slot])?;
            write_storage(device, self.sets[slot], 1, &self.part_a)?;
            write_storage(device, self.sets[slot], 2, &self.part_b)?;
            write_storage(device, self.sets[slot], 3, &self.cnt_a)?;
            write_storage(device, self.sets[slot], 4, &self.cnt_b)?;
            write_storage(device, self.sets[slot], 5, &self.indirect)?;
            write_combined(
                device,
                self.sets[slot],
                6,
                depth_view,
                depth_sampler,
                DEPTH_READ_ONLY,
            )?;
            // El splat lee los parámetros del volumen y escribe en la rejilla atómica
            // de su slot. La transmitancia se publica al forward por el set de escena.
            let buffer_info = vk::DescriptorBufferInfo {
                buffer: volume_ubos[slot],
                offset: 0,
                range: vk::WHOLE_SIZE,
            };
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.sets[slot])
                .dst_binding(8)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .buffer_info(std::slice::from_ref(&buffer_info));
            unsafe { device.update_descriptor_sets(&[write], &[]) };
            write_storage_image(device, self.sets[slot], 9, atomic_views[slot])?;
        }
        Ok(())
    }
}

impl ParticlePool {
    pub fn new(
        gpu: &SharedGpu,
        depth_view: vk::ImageView,
        volume_ubos: [vk::Buffer; FRAMES],
        atomic_views: [vk::ImageView; FRAMES],
    ) -> Result<Self, VulkanError> {
        let device = gpu.device();
        let emitter_set_layout = set_layout(
            device,
            &[
                binding(
                    0,
                    vk::DescriptorType::UNIFORM_BUFFER,
                    vk::ShaderStageFlags::COMPUTE
                        | vk::ShaderStageFlags::VERTEX
                        | vk::ShaderStageFlags::FRAGMENT,
                ),
                binding(
                    1,
                    vk::DescriptorType::STORAGE_BUFFER,
                    vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX,
                ),
                binding(
                    2,
                    vk::DescriptorType::STORAGE_BUFFER,
                    vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX,
                ),
                binding(
                    3,
                    vk::DescriptorType::STORAGE_BUFFER,
                    vk::ShaderStageFlags::COMPUTE,
                ),
                binding(
                    4,
                    vk::DescriptorType::STORAGE_BUFFER,
                    vk::ShaderStageFlags::COMPUTE,
                ),
                binding(
                    5,
                    vk::DescriptorType::STORAGE_BUFFER,
                    vk::ShaderStageFlags::COMPUTE,
                ),
                // Depth del forward para soft particles (F3).
                binding(
                    6,
                    vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    vk::ShaderStageFlags::FRAGMENT,
                ),
                // Sombras volumétricas: parámetros del volumen y rejilla atómica para el splat.
                binding(
                    8,
                    vk::DescriptorType::UNIFORM_BUFFER,
                    vk::ShaderStageFlags::COMPUTE,
                ),
                binding(
                    9,
                    vk::DescriptorType::STORAGE_IMAGE,
                    vk::ShaderStageFlags::COMPUTE,
                ),
            ],
        )?;
        // Pool dedicado (decisión del plan): presupuesto independiente del renderer.
        // Incluye los sets del resolve WBOIT (2 slots × 3 samplers).
        let pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(MAX_SETS + 8)
                    .pool_sizes(&[
                        // Cada set de emisor lleva 2 UBO (params + parámetros del volumen),
                        // 5 buffers de storage, 1 sampler (depth) y 1 storage image (rejilla
                        // atómica). Los 6 samplers extra son del resolve WBOIT.
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::UNIFORM_BUFFER,
                            descriptor_count: MAX_SETS * 2,
                        },
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::STORAGE_BUFFER,
                            descriptor_count: MAX_SETS * 5,
                        },
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                            descriptor_count: MAX_SETS + 6,
                        },
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::STORAGE_IMAGE,
                            descriptor_count: MAX_SETS,
                        },
                    ]),
                None,
            )
        }
        .map_err(|error| vk_error("crear el pool de descriptores de partículas", error))?;

        // Sampler clamp lineal propio para la depth (sin compare: se lee como textura).
        let depth_sampler = unsafe {
            device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .max_lod(16.0),
                None,
            )
        }
        .map_err(|error| vk_error("crear el sampler de depth de partículas", error))?;

        // Layout del resolve WBOIT: accum + reveal + escena, sin push constants
        // (mismo `fullscreen.vert` que usa el composite del renderer).
        let resolve_set_layout = set_layout(
            device,
            &[
                binding(
                    0,
                    vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    vk::ShaderStageFlags::FRAGMENT,
                ),
                binding(
                    1,
                    vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    vk::ShaderStageFlags::FRAGMENT,
                ),
                binding(
                    2,
                    vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    vk::ShaderStageFlags::FRAGMENT,
                ),
            ],
        )?;
        let resolve_sets = [
            alloc_set(device, pool, resolve_set_layout)?,
            alloc_set(device, pool, resolve_set_layout)?,
        ];
        let resolve_layout = pipeline_layout(device, &[resolve_set_layout], 0)?;

        let volumetric_splat_layout = push_layout(
            device,
            emitter_set_layout,
            std::mem::size_of::<PushSplat>() as u32,
            vk::ShaderStageFlags::COMPUTE,
        )?;
        let sim_layout = push_layout(
            device,
            emitter_set_layout,
            std::mem::size_of::<PushSim>() as u32,
            vk::ShaderStageFlags::COMPUTE,
        )?;
        let build_layout = push_layout(
            device,
            emitter_set_layout,
            std::mem::size_of::<PushBuild>() as u32,
            vk::ShaderStageFlags::COMPUTE,
        )?;
        let draw_layout = push_layout(
            device,
            emitter_set_layout,
            std::mem::size_of::<PushDraw>() as u32,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        )?;
        let mut shaders = Vec::new();
        let mut pipelines = Vec::new();
        // El resolve_layout va aquí para que el Drop lo destruya (la validación
        // lo reportó como fuga cuando solo vivía como campo suelto).
        let layouts = vec![
            resolve_layout,
            volumetric_splat_layout,
            sim_layout,
            build_layout,
            draw_layout,
        ];

        let volumetric_splat_pipeline = compute_pipeline(
            device,
            gpu.pipeline_cache(),
            spv("volume_splat"),
            volumetric_splat_layout,
            &mut shaders,
            &mut pipelines,
        )?;
        let sim_pipeline = compute_pipeline(
            device,
            gpu.pipeline_cache(),
            spv("particle_spawn_sim"),
            sim_layout,
            &mut shaders,
            &mut pipelines,
        )?;
        let build_pipeline = compute_pipeline(
            device,
            gpu.pipeline_cache(),
            spv("particle_build_indirect"),
            build_layout,
            &mut shaders,
            &mut pipelines,
        )?;
        let draw_vert = shader(device, spv("particle_render.vert"), &mut shaders)?;
        let draw_frag = shader(device, spv("particle_render.frag"), &mut shaders)?;
        let draw_pipeline = particle_graphics_pipeline(
            device,
            gpu.pipeline_cache(),
            draw_layout,
            draw_vert,
            draw_frag,
            BlendMode::Additive,
            &mut pipelines,
        )?;
        let draw_alpha_pipeline = particle_graphics_pipeline(
            device,
            gpu.pipeline_cache(),
            draw_layout,
            draw_vert,
            draw_frag,
            BlendMode::Alpha,
            &mut pipelines,
        )?;
        // WBOIT: acumulación en 2 adjuntos (RGBA16F + R16F) y resolve fullscreen.
        let wboit_frag = shader(device, spv("particle_wboit.frag"), &mut shaders)?;
        let wboit_pipeline = particle_wboit_pipeline(
            device,
            gpu.pipeline_cache(),
            draw_layout,
            draw_vert,
            wboit_frag,
            &mut pipelines,
        )?;
        let resolve_frag = shader(device, spv("particle_wboit_resolve.frag"), &mut shaders)?;
        let resolve_pipeline = full_screen_pipeline(
            device,
            gpu.pipeline_cache(),
            resolve_layout,
            spv("full.vert"),
            resolve_frag,
            &mut shaders,
            &mut pipelines,
        )?;

        Ok(Self {
            gpu: gpu.clone(),
            set_layout: emitter_set_layout,
            resolve_set_layout,
            pool,
            volumetric_splat_pipeline,
            volumetric_splat_layout,
            sim_pipeline,
            build_pipeline,
            draw_pipeline,
            draw_alpha_pipeline,
            wboit_pipeline,
            resolve_pipeline,
            resolve_layout,
            resolve_sets,
            depth_sampler,
            depth_view,
            volume_ubos,
            atomic_views,
            sim_layout,
            build_layout,
            draw_layout,
            shaders,
            pipelines,
            layouts,
            active: HashMap::new(),
            recycled: Vec::new(),
            frames: 0,
        })
    }

    /// Reserva (o recicla) los buffers del emisor para la capacidad pedida.
    fn ensure(&mut self, id: u64, capacity: u32) -> Result<&mut EmitterGpu, VulkanError> {
        let capacity = capacity.max(MIN_PARTICLES).next_power_of_two();
        if let Some(existing) = self.active.get(&id)
            && existing.capacity >= capacity
        {
            return Ok(self.active.get_mut(&id).expect("presente"));
        }
        // Crecimiento: los frames en vuelo pueden referenciar los buffers viejos; se
        // espera a la GPU antes de destruir nada (pasa solo cuando el editor sube el
        // presupuesto por encima del pool actual, evento raro).
        let needs_new = match self.active.get(&id) {
            Some(existing) => existing.capacity < capacity,
            None => true,
        };
        if needs_new {
            if let Some(old) = self.active.remove(&id) {
                unsafe {
                    let _ = self.gpu.device().device_wait_idle();
                }
                drop(old);
            }
            let entry = EmitterGpu::create(
                &self.gpu,
                capacity,
                self.pool,
                self.set_layout,
                self.depth_view,
                self.depth_sampler,
                self.volume_ubos,
                self.atomic_views,
            )?;
            self.active.insert(id, entry);
        } else if let Some(pos) = self
            .recycled
            .iter()
            .position(|entry| entry.capacity >= capacity)
        {
            let mut entry = self.recycled.remove(pos);
            entry.reset_host_state()?;
            entry.write_sets(
                self.gpu.device(),
                self.depth_view,
                self.depth_sampler,
                self.volume_ubos,
                self.atomic_views,
            )?;
            self.active.insert(id, entry);
        } else {
            let entry = EmitterGpu::create(
                &self.gpu,
                capacity,
                self.pool,
                self.set_layout,
                self.depth_view,
                self.depth_sampler,
                self.volume_ubos,
                self.atomic_views,
            )?;
            self.active.insert(id, entry);
        }
        Ok(self.active.get_mut(&id).expect("insertado"))
    }

    /// Purga de emisores ausentes → reciclaje. Los que ya no caben en el presupuesto se
    /// destruyen, pero solo después de esperar a la GPU (ver `prune`).
    fn prune(&mut self) {
        let cutoff = self.frames.saturating_sub(PRUNE_AFTER_FRAMES);
        let stale: Vec<u64> = self
            .active
            .iter()
            .filter(|(_, entry)| entry.seen < cutoff)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            let Some(entry) = self.active.remove(&id) else {
                continue;
            };
            if self.recycled.len() < MAX_RECYCLED {
                self.recycled.push(entry);
                continue;
            }
            // Reciclaje lleno: este emisor muere y su `Drop` destruye los buffers. Aunque
            // lleva `PRUNE_AFTER_FRAMES` sin aparecer en un lote, los dos slots en vuelo
            // pueden seguir referenciándolos; se espera a la GPU como en `ensure`.
            unsafe {
                let _ = self.gpu.device().device_wait_idle();
            }
            drop(entry);
        }
    }

    /// Reescribe la depth (binding 6) y los sets del resolve tras recrear los targets
    /// (resize). Mismo patrón aceptado que `rewrite_target_descriptors` del renderer.
    pub fn rewrite_targets(
        &mut self,
        scene_view: vk::ImageView,
        accum_view: vk::ImageView,
        reveal_view: vk::ImageView,
        depth_view: vk::ImageView,
    ) -> Result<(), VulkanError> {
        let device = self.gpu.device();
        self.depth_view = depth_view;
        let volume_ubos = self.volume_ubos;
        let atomic_views = self.atomic_views;
        let entries: Vec<&EmitterGpu> = self.active.values().collect();
        for entry in &entries {
            entry.write_sets(
                device,
                depth_view,
                self.depth_sampler,
                volume_ubos,
                atomic_views,
            )?;
        }
        let sets: Vec<vk::DescriptorSet> = self.active.values().flat_map(|e| e.sets).collect();
        for set in sets {
            write_combined(
                device,
                set,
                6,
                depth_view,
                self.depth_sampler,
                DEPTH_READ_ONLY,
            )?;
        }
        for slot in 0..2 {
            write_combined(
                device,
                self.resolve_sets[slot],
                0,
                accum_view,
                self.depth_sampler,
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.resolve_sets[slot],
                1,
                reveal_view,
                self.depth_sampler,
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.resolve_sets[slot],
                2,
                scene_view,
                self.depth_sampler,
                vk::ImageLayout::GENERAL,
            )?;
        }
        Ok(())
    }

    /// Pipeline/layout del splat de densidad (F7), para el pase volumétrico.
    pub fn volumetric_splat_pipeline(&self) -> vk::Pipeline {
        self.volumetric_splat_pipeline
    }

    pub fn volumetric_splat_layout(&self) -> vk::PipelineLayout {
        self.volumetric_splat_layout
    }

    /// Emisores que proyectan sombra (humo/niebla) con su set y buffer de lectura. El sim
    /// acaba de escribir el buffer opuesto a `read_is_a`, que es el que debe esparcir densidad.
    pub fn volumetric_casters(
        &self,
        batches: &[ParticleBatch],
        slot: usize,
    ) -> Vec<(u32, vk::DescriptorSet, u32)> {
        batches
            .iter()
            .filter(|batch| {
                batch.params.misc[0] == crate::engine3d::particles::MaterialKind::Smoke.as_u32()
                    || batch.params.misc[0]
                        == crate::engine3d::particles::MaterialKind::Fog.as_u32()
            })
            .filter_map(|batch| {
                self.active
                    .get(&batch.id)
                    .map(|entry| (batch.max_particles, entry.sets[slot], batch.read_is_a ^ 1))
            })
            .collect()
    }

    /// Reenlaza el UBO y la rejilla atómica tras reasignar el volumen por un cambio de tier.
    pub fn rewrite_volumetric_views(
        &mut self,
        volume: &super::volumetric::VolumetricState,
    ) -> Result<(), VulkanError> {
        for slot in 0..FRAMES {
            self.volume_ubos[slot] = volume.ubo(slot).buffer;
            self.atomic_views[slot] = volume.atomic_view(slot);
        }
        self.rewrite_volume_sets()
    }

    /// Reescribe bindings 8/9 en todos los emisores activos con las vistas actuales.
    fn rewrite_volume_sets(&self) -> Result<(), VulkanError> {
        let device = self.gpu.device();
        for entry in self.active.values() {
            entry.write_sets(
                device,
                self.depth_view,
                self.depth_sampler,
                self.volume_ubos,
                self.atomic_views,
            )?;
        }
        Ok(())
    }

    /// Paso de cómputo por emisor: fill del contador de salida, barreras, sim y
    /// build_indirect. Se graba ANTES de cualquier pase gráfico del frame.
    pub fn sim(
        &mut self,
        slot: usize,
        batches: &[ParticleBatch],
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) -> Result<(), VulkanError> {
        self.frames += 1;
        let frames = self.frames;
        // Handles copiados antes del bucle: `entry` toma prestado `self.active` mutable
        // durante todo el cuerpo y los campos de pipeline ya no se alcanzan por `self`.
        let sim_pipeline = self.sim_pipeline;
        let sim_layout = self.sim_layout;
        let build_pipeline = self.build_pipeline;
        let build_layout = self.build_layout;
        for batch in batches {
            let entry = self.ensure(batch.id, batch.max_particles)?;
            entry.seen = frames;
            // Reset pedido por el engine (F6): el clima se reemplazó con el mismo id o
            // la escena se restauró — las partículas viejas mueren al instante en vez
            // de esperar su vida natural. Escritura CPU sobre contadores/indirecto: en
            // el peor caso un frame en vuelo dibuja 0 instancias (inofensivo y único).
            if batch.reset == 1 {
                entry.reset_host_state()?;
            }
            entry.params[slot].write(0, bytes_of(&batch.params))?;

            let read_is_a = batch.read_is_a == 1;
            // Contadores: entrada = lo que escribió el sim del frame anterior; salida =
            // el opuesto, que este frame reinicia con fill (precisión 2).
            let in_counter = if read_is_a {
                &entry.cnt_a
            } else {
                &entry.cnt_b
            };
            let out_counter = if read_is_a {
                &entry.cnt_b
            } else {
                &entry.cnt_a
            };
            let read_particles = if read_is_a {
                &entry.part_a
            } else {
                &entry.part_b
            };
            let write_particles = if read_is_a {
                &entry.part_b
            } else {
                &entry.part_a
            };

            unsafe {
                // 1. Reset del contador de SALIDA (transfer, fuera de render pass).
                device.cmd_fill_buffer(cmd, out_counter.buffer, 0, 4, 0);
            }
            // 2. Barrera del reset: TRANSFER_WRITE -> COMPUTE.
            buffer_barriers(
                device,
                cmd,
                &[out_counter.buffer],
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::TRANSFER_WRITE,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
            );
            // 3. Visibilidad de lo que este dispatch lee: escrituras de compute de frames
            //    anteriores (partículas + contador de entrada + indirecto) y lectura de
            //    vértice del draw anterior (WAR sobre el buffer que este frame escribe).
            buffer_barriers(
                device,
                cmd,
                &[
                    read_particles.buffer,
                    in_counter.buffer,
                    entry.indirect.buffer,
                ],
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::VERTEX_SHADER,
                vk::AccessFlags::SHADER_WRITE | vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
            );
            unsafe {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, sim_pipeline);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    sim_layout,
                    0,
                    &[entry.sets[slot]],
                    &[],
                );
                let push = PushSim {
                    dt: batch.dt,
                    spawn: batch.spawn,
                    read_is_a: batch.read_is_a,
                    seed: batch.seed,
                };
                device.cmd_push_constants(
                    cmd,
                    sim_layout,
                    vk::ShaderStageFlags::COMPUTE,
                    0,
                    bytes_of(&push),
                );
                // Dispatch indirecto: grupos escritos por `build_indirect.comp` del frame
                // anterior (latencia 1 frame, autosaneante; semilla CPU = 8 grupos).
                device.cmd_dispatch_indirect(cmd, entry.indirect.buffer, INDIRECT_DISPATCH_OFFSET);
            }
            // 4. Salida del sim visible para `build_indirect`.
            buffer_barriers(
                device,
                cmd,
                &[write_particles.buffer, out_counter.buffer],
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_WRITE,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
            );
            unsafe {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, build_pipeline);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    build_layout,
                    0,
                    &[entry.sets[slot]],
                    &[],
                );
                let push = PushBuild {
                    read_is_a: batch.read_is_a,
                    next_spawn: batch.next_spawn,
                };
                device.cmd_push_constants(
                    cmd,
                    build_layout,
                    vk::ShaderStageFlags::COMPUTE,
                    0,
                    bytes_of(&push),
                );
                device.cmd_dispatch(cmd, 1, 1, 1);
            }
            // 5. Compute -> Graphics: las partículas escritas pasan a lectura de vértice y
            //    el buffer indirecto pasa a consumo de `cmd_draw_indirect`.
            buffer_barriers(
                device,
                cmd,
                &[write_particles.buffer],
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_WRITE,
                vk::PipelineStageFlags::VERTEX_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::SHADER_READ,
            );
            buffer_barriers(
                device,
                cmd,
                &[entry.indirect.buffer],
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_WRITE,
                vk::PipelineStageFlags::DRAW_INDIRECT,
                vk::AccessFlags::INDIRECT_COMMAND_READ,
            );
        }
        if frames.is_multiple_of(PRUNE_INTERVAL) {
            self.prune();
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod budget_tests;
mod pipelines;
mod renderer;

use pipelines::{
    BlendMode, buffer_barriers, compute_pipeline, full_screen_pipeline, particle_graphics_pipeline,
    particle_wboit_pipeline, push_layout,
};

impl Drop for ParticlePool {
    fn drop(&mut self) {
        let device = self.gpu.device();
        unsafe {
            let _ = device.device_wait_idle();
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline, None);
            }
            for layout in self.layouts.drain(..) {
                device.destroy_pipeline_layout(layout, None);
            }
            for shader in self.shaders.drain(..) {
                device.destroy_shader_module(shader, None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_descriptor_set_layout(self.resolve_set_layout, None);
            device.destroy_sampler(self.depth_sampler, None);
        }
    }
}
