use super::*;

pub struct SetLayouts {
    pub scene: vk::DescriptorSetLayout,
    pub albedo: vk::DescriptorSetLayout,
    pub probe: vk::DescriptorSetLayout,
    pub joints: vk::DescriptorSetLayout,
    pub empty: vk::DescriptorSetLayout,
    /// Arrays de texturas de los material maps (set 4 del forward): 0 = estándar,
    /// 1 = array de modelos. Los dos a la vez porque cada mapa elige el suyo.
    pub maps: vk::DescriptorSetLayout,
    pub gizmo: vk::DescriptorSetLayout,
    pub hud: vk::DescriptorSetLayout,
    pub full: vk::DescriptorSetLayout,
    pub taa: vk::DescriptorSetLayout,
    pub denoise: vk::DescriptorSetLayout,
    pub rt: vk::DescriptorSetLayout,
    pub bvh: vk::DescriptorSetLayout,
    pub sky_bg: vk::DescriptorSetLayout,
    /// SSR dedicado: depth/normal/color + prefijo de cámara del UBO de escena.
    pub ssr: vk::DescriptorSetLayout,
}

impl SetLayouts {
    /// Destruye los layouts. Se llama en `Drop` del renderer, después de destruir los pipeline
    /// layouts y el descriptor pool, que son los únicos objetos que los referencian.
    pub fn destroy(&self, device: &ash::Device) {
        use ash::vk::Handle;

        let all = [
            self.scene,
            self.albedo,
            self.probe,
            self.joints,
            self.empty,
            self.maps,
            self.gizmo,
            self.hud,
            self.full,
            self.taa,
            self.denoise,
            self.rt,
            self.bvh,
            self.sky_bg,
            self.ssr,
        ];
        // Hay que deduplicar: 14 campos no son 14 objetos. `create_sets` hace `let taa = full;`
        // (los dos comparten layout), así que sin esto se destruía el mismo handle dos veces y la
        // validación lo devolvía como `vkDestroyDescriptorSetLayout(): ... Invalid Object`.
        let mut seen: Vec<u64> = Vec::with_capacity(all.len());
        for layout in all {
            let raw = layout.as_raw();
            if seen.contains(&raw) {
                continue;
            }
            seen.push(raw);
            unsafe { device.destroy_descriptor_set_layout(layout, None) };
        }
    }
}

/// Contrato del set dedicado de SSR (espejo de `ssr.frag`). El UBO es el `scene_ubo` existente;
/// el shader solo declara su prefijo de cámara, por lo que no se modifica ningún layout de RT.
fn ssr_bindings() -> [vk::DescriptorSetLayoutBinding<'static>; 5] {
    let fragment = vk::ShaderStageFlags::FRAGMENT;
    [
        binding(0, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment),
        binding(1, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment),
        binding(2, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment),
        binding(3, vk::DescriptorType::UNIFORM_BUFFER, fragment),
        binding(4, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment),
    ]
}

pub fn create_sets(
    device: &ash::Device,
) -> Result<(vk::DescriptorPool, SetLayouts, DescriptorSets), VulkanError> {
    let scene = set_layout(
        device,
        &[
            binding(
                0,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
            ),
            binding(
                1,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // Sombras volumétricas: transmitancia 3D y parámetros del volumen, para que
            // el forward atenúe la luz directa sobre el suelo y los objetos (F7).
            binding(
                2,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            binding(
                3,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // Seis view-proj de sonda para el pase multiview (solo lo lee el vertex shader).
            binding(
                4,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::ShaderStageFlags::VERTEX,
            ),
        ],
    )?;
    let albedo = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            vk::ShaderStageFlags::FRAGMENT,
        )],
    )?;
    let probe = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            vk::ShaderStageFlags::FRAGMENT,
        )],
    )?;
    let joints = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::STORAGE_BUFFER,
            vk::ShaderStageFlags::VERTEX,
        )],
    )?;
    let empty = set_layout(device, &[])?;
    // Material maps del forward (set 4): los arrays de texturas a la vez. El set
    // de albedo (set 1) solo puede enlazar uno por lote, y los mapas de una pieza se
    // empaquetan por separado: su albedo puede estar en el estándar y su normal en el
    // de normales (BC5). Cada componente de `v_material_maps` elige binding por el signo.
    let maps = set_layout(
        device,
        &[
            // b0 = array estándar (RGBA8). MR, AO, emisivo y normales no hi-res.
            binding(
                0,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // b1 = array de modelos (BC7): MR, AO, emisivo y normales de ese lado.
            binding(
                1,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // b2 = array de normales (BC5): solo normal maps hi-res. La z se
            // reconstruye en el shader.
            binding(
                2,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
        ],
    )?;
    let gizmo = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::UNIFORM_BUFFER,
            vk::ShaderStageFlags::VERTEX,
        )],
    )?;
    let hud = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            vk::ShaderStageFlags::FRAGMENT,
        )],
    )?;
    let full = set_layout(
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
            binding(
                3,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // composite: world.w = metallic, para dar F0 por material.
            binding(
                4,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // composite: albedo.a = flag/Fresnel de material reflectivo.
            binding(
                5,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
        ],
    )?;
    let sky_bg = set_layout(
        device,
        &[binding(
            0,
            vk::DescriptorType::UNIFORM_BUFFER,
            vk::ShaderStageFlags::FRAGMENT,
        )],
    )?;
    // TAA y denoise comparten forma (3 samplers de color en set 0), así que reutilizan el MISMO
    // layout: `SetLayouts` tiene 13 campos pero 12 objetos, y `SetLayouts::destroy` deduplica.
    let taa = full;
    let denoise = set_layout(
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
    let ssr = set_layout(device, &ssr_bindings())?;
    let rt_stages = vk::ShaderStageFlags::RAYGEN_KHR
        | vk::ShaderStageFlags::MISS_KHR
        | vk::ShaderStageFlags::CLOSEST_HIT_KHR;
    let rt = set_layout(
        device,
        &[
            binding(0, vk::DescriptorType::UNIFORM_BUFFER, rt_stages),
            binding(1, vk::DescriptorType::STORAGE_IMAGE, rt_stages),
            binding(2, vk::DescriptorType::ACCELERATION_STRUCTURE_KHR, rt_stages),
            binding(3, vk::DescriptorType::STORAGE_BUFFER, rt_stages),
            binding(4, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, rt_stages),
            binding(5, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, rt_stages),
            binding(6, vk::DescriptorType::STORAGE_BUFFER, rt_stages),
            // Alpha del G-buffer: flag de material reflectivo calculado en forward.frag.
            binding(7, vk::DescriptorType::COMBINED_IMAGE_SAMPLER, rt_stages),
        ],
    )?;
    let bvh = set_layout(
        device,
        &[
            binding(
                0,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                1,
                vk::DescriptorType::STORAGE_BUFFER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                2,
                vk::DescriptorType::STORAGE_BUFFER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                3,
                vk::DescriptorType::STORAGE_BUFFER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                4,
                vk::DescriptorType::STORAGE_IMAGE,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                5,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                6,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::COMPUTE,
            ),
            binding(
                7,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::COMPUTE,
            ),
        ],
    )?;
    let pool = unsafe {
        device.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default()
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                .max_sets(128)
                .pool_sizes(&[
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::UNIFORM_BUFFER,
                        descriptor_count: 64,
                    },
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                        // 126 en uso: los tres arrays del set 4 (`maps`) suman 6.
                        descriptor_count: 160,
                    },
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::STORAGE_BUFFER,
                        descriptor_count: 64,
                    },
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::STORAGE_IMAGE,
                        descriptor_count: 16,
                    },
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::ACCELERATION_STRUCTURE_KHR,
                        descriptor_count: 4,
                    },
                ]),
            None,
        )
    }
    .map_err(|error| vk_error("crear el pool de descriptores", error))?;
    let layouts = SetLayouts {
        scene,
        albedo,
        probe,
        joints,
        empty,
        maps,
        gizmo,
        hud,
        full,
        taa,
        denoise,
        rt,
        bvh,
        sky_bg,
        ssr,
    };
    let sets = DescriptorSets {
        scene: [
            alloc_set(device, pool, scene)?,
            alloc_set(device, pool, scene)?,
        ],
        albedo: [
            alloc_set(device, pool, albedo)?,
            alloc_set(device, pool, albedo)?,
        ],
        // Misma layout que `albedo`: el shader no cambia, solo se enlaza otra imagen.
        model_albedo: [
            alloc_set(device, pool, albedo)?,
            alloc_set(device, pool, albedo)?,
        ],
        mid_albedo: [
            alloc_set(device, pool, albedo)?,
            alloc_set(device, pool, albedo)?,
        ],
        probe: [
            alloc_set(device, pool, probe)?,
            alloc_set(device, pool, probe)?,
        ],
        joints: [
            alloc_set(device, pool, joints)?,
            alloc_set(device, pool, joints)?,
        ],
        empty: alloc_set(device, pool, empty)?,
        maps: [
            alloc_set(device, pool, maps)?,
            alloc_set(device, pool, maps)?,
        ],
        mid_maps: [
            alloc_set(device, pool, maps)?,
            alloc_set(device, pool, maps)?,
        ],
        gizmo: [
            alloc_set(device, pool, gizmo)?,
            alloc_set(device, pool, gizmo)?,
        ],
        hud: [alloc_set(device, pool, hud)?, alloc_set(device, pool, hud)?],
        rt: [
            [alloc_set(device, pool, rt)?, alloc_set(device, pool, rt)?],
            [alloc_set(device, pool, rt)?, alloc_set(device, pool, rt)?],
        ],
        bvh: [
            [alloc_set(device, pool, bvh)?, alloc_set(device, pool, bvh)?],
            [alloc_set(device, pool, bvh)?, alloc_set(device, pool, bvh)?],
        ],
        taa: [alloc_set(device, pool, taa)?, alloc_set(device, pool, taa)?],
        ssr: [alloc_set(device, pool, ssr)?, alloc_set(device, pool, ssr)?],
        denoise: [
            alloc_set(device, pool, denoise)?,
            alloc_set(device, pool, denoise)?,
        ],
        denoise_extra: [
            [
                alloc_set(device, pool, denoise)?,
                alloc_set(device, pool, denoise)?,
                alloc_set(device, pool, denoise)?,
            ],
            [
                alloc_set(device, pool, denoise)?,
                alloc_set(device, pool, denoise)?,
                alloc_set(device, pool, denoise)?,
            ],
        ],
        composite: [
            alloc_set(device, pool, full)?,
            alloc_set(device, pool, full)?,
        ],
        present: [
            alloc_set(device, pool, full)?,
            alloc_set(device, pool, full)?,
        ],
        sky: [
            alloc_set(device, pool, full)?,
            alloc_set(device, pool, full)?,
        ],
        sky_bg: [
            alloc_set(device, pool, sky_bg)?,
            alloc_set(device, pool, sky_bg)?,
        ],
    };
    Ok((pool, layouts, sets))
}

pub fn binding(
    slot: u32,
    ty: vk::DescriptorType,
    stages: vk::ShaderStageFlags,
) -> vk::DescriptorSetLayoutBinding<'static> {
    vk::DescriptorSetLayoutBinding::default()
        .binding(slot)
        .descriptor_type(ty)
        .descriptor_count(1)
        .stage_flags(stages)
}

pub fn set_layout(
    device: &ash::Device,
    bindings: &[vk::DescriptorSetLayoutBinding<'_>],
) -> Result<vk::DescriptorSetLayout, VulkanError> {
    unsafe {
        device.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
            None,
        )
    }
    .map_err(|error| vk_error("crear un descriptor set layout", error))
}

pub fn alloc_set(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
) -> Result<vk::DescriptorSet, VulkanError> {
    let layouts = [layout];
    unsafe {
        device.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts),
        )
    }
    .map_err(|error| vk_error("reservar un descriptor set", error))
    .map(|sets| sets[0])
}

pub fn pipeline_layout(
    device: &ash::Device,
    sets: &[vk::DescriptorSetLayout],
    push: u32,
) -> Result<vk::PipelineLayout, VulkanError> {
    let range = vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
        .offset(0)
        .size(push);
    let ranges = if push == 0 {
        &[][..]
    } else {
        std::slice::from_ref(&range)
    };
    unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(sets)
                .push_constant_ranges(ranges),
            None,
        )
    }
    .map_err(|error| vk_error("crear un pipeline layout", error))
}

/// Layout de los pipelines de sombras: UN único rango de push constants de 80 bytes,
/// solo para VERTEX. Espejo de `CascadePush { mat4 view_proj; vec4 joint_base; }`:
/// la matriz de la cascada va en 0..64 y la base de paleta del caster skinned en 64..80
/// (`x` = base, `y/z/w` = 0). Esto sustituye al parcheo del UBO de escena entre draws.
pub fn shadow_pipeline_layout(
    device: &ash::Device,
    sets: &[vk::DescriptorSetLayout],
) -> Result<vk::PipelineLayout, VulkanError> {
    let range = [vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::VERTEX)
        .offset(0)
        .size(80)];
    unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(sets)
                .push_constant_ranges(&range),
            None,
        )
    }
    .map_err(|error| vk_error("crear el pipeline layout de sombras", error))
}

#[track_caller]
pub fn shader(
    device: &ash::Device,
    bytes: &[u8],
    keep: &mut Vec<vk::ShaderModule>,
) -> Result<vk::ShaderModule, VulkanError> {
    let words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();
    let module = unsafe {
        device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
    }
    .map_err(|error| {
        // El SPIR-V va embebido: la ubicación Rust identifica el shader exacto.
        let at = std::panic::Location::caller();
        vk_error(
            &format!(
                "crear un shader module ({}:{}, {} bytes)",
                at.file(),
                at.line(),
                bytes.len()
            ),
            error,
        )
    })?;
    keep.push(module);
    Ok(module)
}

pub fn sampler(
    device: &ash::Device,
    _compare: bool,
    address: vk::SamplerAddressMode,
) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(address)
                .address_mode_v(address)
                .address_mode_w(address)
                .max_lod(16.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear un sampler", error))
}

/// Sampler de texturas de material: lineal/mipmap lineal con anisotropía
/// capada a `min(16, límite del adaptador)`. La feature `samplerAnisotropy`
/// ya está habilitada en el device (incondicional, `gpu/context.rs`), así que
/// basta no pasarse del límite anunciado. Solo para materiales: los samplers
/// de post/volumen/egui siguen en `sampler()` sin anisotropía.
pub fn material_sampler(
    device: &ash::Device,
    address: vk::SamplerAddressMode,
    max_anisotropy_limit: f32,
) -> Result<vk::Sampler, VulkanError> {
    let max_anisotropy = max_anisotropy_limit.min(16.0);
    let anisotropy_enable = max_anisotropy > 1.0;
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(address)
                .address_mode_v(address)
                .address_mode_w(address)
                .anisotropy_enable(anisotropy_enable)
                .max_anisotropy(if anisotropy_enable {
                    max_anisotropy
                } else {
                    1.0
                })
                .max_lod(16.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler de material", error))
}

pub fn nearest_sampler(device: &ash::Device) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST)
                .min_filter(vk::Filter::NEAREST)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .max_lod(0.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler nearest de profundidad", error))
}

pub fn compare_sampler(device: &ash::Device) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .compare_enable(true)
                .compare_op(vk::CompareOp::LESS_OR_EQUAL),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler de sombras", error))
}

pub fn write_uniform(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    buffer: &GpuBuffer,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorBufferInfo {
        buffer: buffer.buffer,
        offset: 0,
        range: buffer.size,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
        .buffer_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_storage(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    buffer: &GpuBuffer,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorBufferInfo {
        buffer: buffer.buffer,
        offset: 0,
        range: buffer.size,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
        .buffer_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_combined(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    view: vk::ImageView,
    sampler: vk::Sampler,
    layout: vk::ImageLayout,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorImageInfo {
        sampler,
        image_view: view,
        image_layout: layout,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .image_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_storage_image(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    view: vk::ImageView,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorImageInfo {
        sampler: vk::Sampler::null(),
        image_view: view,
        image_layout: vk::ImageLayout::GENERAL,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::STORAGE_IMAGE)
        .image_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_acceleration(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    accel: vk::AccelerationStructureKHR,
) -> Result<(), VulkanError> {
    let structures = [accel];
    let mut write_as = vk::WriteDescriptorSetAccelerationStructureKHR::default()
        .acceleration_structures(&structures);
    let mut write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::ACCELERATION_STRUCTURE_KHR)
        .push_next(&mut write_as);
    write.descriptor_count = 1;
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssr_descriptor_bindings_match_shader_contract() {
        let bindings = ssr_bindings();
        assert_eq!(
            bindings
                .iter()
                .map(|binding| binding.binding)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4]
        );
        assert_eq!(
            bindings
                .iter()
                .map(|binding| binding.descriptor_type)
                .collect::<Vec<_>>(),
            vec![
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            ]
        );
        assert!(bindings.iter().all(|binding| {
            binding.stage_flags == vk::ShaderStageFlags::FRAGMENT && binding.descriptor_count == 1
        }));
    }
}
