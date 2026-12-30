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
            // Point lights: bound active list (max 8 light structs) for the forward fragment.
            binding(
                5,
                vk::DescriptorType::UNIFORM_BUFFER,
                vk::ShaderStageFlags::FRAGMENT,
            ),
            // Omnidirectional point shadow depth layers (`slot * 6 + face`).
            binding(
                6,
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::ShaderStageFlags::FRAGMENT,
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
                        descriptor_count: 72,
                    },
                    vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                        // 126 en uso + puntos de luz (2 sets + miniatura).
                        descriptor_count: 176,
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

/// Layout de los pipelines de sombras: UN único rango de push constants de 80 bytes,
/// solo para VERTEX. Espejo de `CascadePush { mat4 view_proj; vec4 joint_base; }`:
/// la matriz de la cascada va en 0..64 y la base de paleta del caster skinned en 64..80
/// (`x` = base, `y/z/w` = 0). Así no se parchea el UBO de escena entre draws.
pub fn shadow_pipeline_layout(
    device: &ash::Device,
    sets: &[vk::DescriptorSetLayout],
) -> Result<vk::PipelineLayout, VulkanError> {
    pipeline_layout_stages(device, sets, vk::ShaderStageFlags::VERTEX, 80)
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
