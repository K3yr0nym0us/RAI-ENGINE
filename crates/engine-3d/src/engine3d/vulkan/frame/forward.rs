use super::*;

impl FrameRenderer {
    pub fn forward_pipes(&self, base: Pipes, ssr: bool) -> Pipes {
        let samples = if self.msaa_samples > 1 {
            self.msaa_samples
        } else {
            1
        };
        self.overlay_gbuffer_pipes_mode(base, self.gbuffer_mask, samples, ssr)
    }

    /// Overlay tradicional usado por las capturas de probes. También conserva el camino RT.
    pub fn overlay_gbuffer_pipes(&self, base: Pipes, mask: GbufferMask, samples: u32) -> Pipes {
        self.overlay_gbuffer_pipes_mode(base, mask, samples, false)
    }

    fn overlay_gbuffer_pipes_mode(
        &self,
        base: Pipes,
        mask: GbufferMask,
        samples: u32,
        ssr: bool,
    ) -> Pipes {
        self.gbuffer_pipe_cache
            .get(&(mask, samples))
            .map(|set| {
                if ssr {
                    set.overlay_ssr(base)
                } else {
                    set.overlay(base)
                }
            })
            .unwrap_or(base)
    }

    /// `Pipes` con los pipelines de solo-profundidad (sin adjuntos de color) para el segundo pase.
    pub fn depth_pipes(&self, base: Pipes) -> Pipes {
        let mut pipes = base;
        pipes.forward = self.depth_pipelines[0];
        pipes.skinned = self.depth_pipelines[1];
        pipes
    }

    pub fn pipe_handles(&self) -> Pipes {
        // Índices fijos del registro raster 1× (taa=8 … gizmo_lines=14). Un pipeline
        // extra *antes* de present desplaza composite/present: UNORM sobre el swapchain
        // y el set `full` de composite enlazado como si fuera present.
        Pipes {
            forward: self.pipelines[0],
            forward_blend: self.pipelines[1],
            skinned: self.pipelines[2],
            skinned_blend: self.pipelines[3],
            shadow: self.pipelines[4],
            shadow_skinned: self.pipelines[5],
            gizmo: self.pipelines[6],
            hud: self.pipelines[7],
            taa: self.pipelines[8],
            ssr: self.pipelines[9],
            denoise: self.pipelines[11],
            composite: self.pipelines[12],
            present: self.pipelines[13],
            gizmo_lines: self.pipelines[14],
            sky: self.pipelines[13],
        }
    }

    pub fn prepare_uploads(
        &mut self,
        slot: usize,
        input: &FrameInput<'_>,
    ) -> Result<(), VulkanError> {
        let instance_slices = input
            .static_batches
            .iter()
            .map(|batch| batch.instances)
            .chain(
                input
                    .shadow_static_batches
                    .iter()
                    .map(|batch| batch.instances),
            )
            .chain(
                input
                    .static_transparent_batches
                    .iter()
                    .map(|batch| batch.instances),
            )
            .chain(input.skinned_batches.iter().map(|batch| batch.instances))
            .chain(
                input
                    .shadow_skinned_batches
                    .iter()
                    .map(|batch| batch.instances),
            )
            .chain(
                input
                    .skinned_transparent_batches
                    .iter()
                    .map(|batch| batch.instances),
            );
        let instance_plan = plan_unique_slices(instance_slices);
        let offset_of = |slice: &[u8]| slice_offset(&instance_plan.offsets, slice);
        let static_offsets: Vec<u64> = input
            .static_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        let shadow_offsets: Vec<u64> = input
            .shadow_static_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        let static_transparent_offsets: Vec<u64> = input
            .static_transparent_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        let skinned_offsets: Vec<u64> = input
            .skinned_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        let shadow_skinned_offsets: Vec<u64> = input
            .shadow_skinned_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        let skinned_transparent_offsets: Vec<u64> = input
            .skinned_transparent_batches
            .iter()
            .map(|batch| offset_of(batch.instances))
            .collect();
        self.hud_offset = align_up(instance_plan.total as u32, 256) as u64;
        let hud_offset = self.hud_offset as usize;
        let inst_need = (hud_offset + input.hud_instances.len()).max(4);
        let gpu = self.gpu.clone();
        // El plan de paletas va primero: sus bases se parchean en el campo
        // `joint_base` de cada instancia skinned YA empaquetada (sin push
        // constants por draw ni `Vec` de bases).
        let palettes = input
            .skinned_batches
            .iter()
            .flat_map(|batch| batch.palettes.iter().copied())
            .chain(
                input
                    .skinned_transparent_batches
                    .iter()
                    .flat_map(|batch| batch.palettes.iter().copied()),
            )
            .chain(
                input
                    .shadow_skinned_batches
                    .iter()
                    .flat_map(|batch| batch.palettes.iter().copied()),
            );
        let palette_plan = plan_unique_palettes(palettes);
        // Crecer antes de mapear (sustituir el buffer invalida el slice) y
        // empaquetar DIRECTO en el slot: sin `Vec` intermedio ni segunda copia.
        Self::grow_host(&gpu, &mut self.instances[slot], inst_need as u64, "inst")?;
        {
            let dst = self.instances[slot].mapped_slice_mut()?;
            instance_plan.write_into(dst);
            for (batch, offset) in input.skinned_batches.iter().zip(skinned_offsets.iter()) {
                patch_joint_bases(dst, *offset, batch.palettes, &palette_plan.bases);
            }
            for (batch, offset) in input
                .skinned_transparent_batches
                .iter()
                .zip(skinned_transparent_offsets.iter())
            {
                patch_joint_bases(dst, *offset, batch.palettes, &palette_plan.bases);
            }
            for (batch, offset) in input
                .shadow_skinned_batches
                .iter()
                .zip(shadow_skinned_offsets.iter())
            {
                patch_joint_bases(dst, *offset, batch.palettes, &palette_plan.bases);
            }
            dst[instance_plan.total..hud_offset].fill(0);
            dst[hud_offset..hud_offset + input.hud_instances.len()]
                .copy_from_slice(input.hud_instances);
            if instance_plan.total == 0 && input.hud_instances.is_empty() {
                dst[..4].fill(0);
            }
        }
        self.instances[slot].flush_mapped()?;
        let joints_need = palette_plan.total.max(4);
        Self::grow_host(&gpu, &mut self.joints[slot], joints_need as u64, "joints")?;
        {
            let dst = self.joints[slot].mapped_slice_mut()?;
            if palette_plan.total == 0 {
                dst[..4].fill(0);
            } else {
                palette_plan.write_into(dst);
            }
        }
        self.joints[slot].flush_mapped()?;
        write_storage(
            self.gpu.device(),
            self.sets.joints[slot],
            0,
            &self.joints[slot],
        )?;
        self.static_offsets = static_offsets;
        self.shadow_offsets = shadow_offsets;
        self.static_transparent_offsets = static_transparent_offsets;
        self.skinned_offsets = skinned_offsets;
        self.shadow_skinned_offsets = shadow_skinned_offsets;
        self.skinned_transparent_offsets = skinned_transparent_offsets;
        Ok(())
    }

    pub fn grow_host(
        gpu: &SharedGpu,
        buffer: &mut GpuBuffer,
        size: u64,
        name: &str,
    ) -> Result<(), VulkanError> {
        if buffer.size >= size {
            return Ok(());
        }
        // Los buffers de geometría RT/BVH (`geos`, `nodes`, `tris`, `materials`) son
        // compartidos por los dos slots en vuelo: el frame hermano puede seguir leyendo el
        // buffer anterior cuando este crece. Se espera a la GPU antes de soltarlo, igual que
        // hace `ParticlePool::ensure`; el crecimiento es un evento raro.
        unsafe {
            let _ = gpu.device().device_wait_idle();
        }
        *buffer = host_buffer(gpu, size.next_power_of_two(), name)?;
        Ok(())
    }

    pub fn forward_pass(
        &mut self,
        slot: usize,
        input: &FrameInput<'_>,
        pipes: &Pipes,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) -> Result<(), VulkanError> {
        let extent = self.targets.extent;
        let resolve = self.targets.color_views();
        // `ms.samples == msaa_samples`: si el G-buffer no se recreó aún para este nivel, se cae
        // al camino de 1× en vez de mezclar pipelines y adjuntos con muestras distintas.
        let msaa = self.msaa_samples > 1
            && self
                .targets
                .ms
                .as_ref()
                .is_some_and(|ms| ms.samples == self.msaa_samples);
        // Sin MSAA el fondo se copia 1:1 a la escena. Con MSAA no se puede copiar (Vulkan exige el
        // mismo número de muestras en origen y destino, VUID-vkCmdCopyImage-srcImage-00136), así
        // que el quad del cielo se dibuja dentro del propio pase multisampleado.
        if !msaa {
            copy_color(
                device,
                cmd,
                &self.targets.background,
                &self.targets.scene,
                extent,
                0,
            );
        }
        // RT tiene prioridad explícita: incluso con flags inconsistentes nunca recibe la variante SSR.
        let ssr = input.ssr && !input.raytracing;
        let color_pipes = self.forward_pipes(*pipes, ssr);
        // Vistas multisampleadas copiadas fuera del borrow: los pases necesitan `&mut self` para
        // registrar los layouts de profundidad y `self.targets.ms` prestado no convive con eso.
        let ms_pack: Option<([Option<vk::ImageView>; 5], vk::ImageView)> = if msaa {
            self.targets
                .ms
                .as_ref()
                .map(|ms| (Targets::ms_views(ms), ms.depth.view))
        } else {
            None
        };
        match ms_pack {
            Some((ms_views, ms_depth)) => {
                // `clear = true`: el adjunto de escena empieza vacío y el quad del cielo lo pinta.
                begin_color_ms(device, cmd, &ms_views, ms_depth, &resolve, extent, true);
                set_viewport(device, cmd, extent);
                unsafe {
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, color_pipes.sky);
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.layout_full,
                        0,
                        &[self.sets.sky[slot]],
                        &[],
                    );
                    device.cmd_draw(cmd, 3, 1, 0, 0);
                }
                self.draw_forward(slot, input, &color_pipes, device, cmd, 0.0);
                self.draw_forward(slot, input, &color_pipes, device, cmd, 1.0);
                unsafe { device.cmd_end_rendering(cmd) };
                // La profundidad del pase MSAA se descarta: se vuelve a rasterizar la geometría
                // opaca contra `targets.depth` con el fragment shader del forward, para conservar
                // el `discard` del alfa cortado y no resolver un adjunto de profundidad.
                let depth_image = self.targets.depth.image;
                transition_depth(
                    device,
                    cmd,
                    depth_image,
                    &mut self.depth_layout,
                    DEPTH_ATTACHMENT,
                );
                begin_depth(device, cmd, self.targets.depth.view, extent);
                set_viewport(device, cmd, extent);
                let depth_pipes = self.depth_pipes(*pipes);
                self.draw_forward(slot, input, &depth_pipes, device, cmd, 0.0);
                unsafe { device.cmd_end_rendering(cmd) };
                transition_depth(
                    device,
                    cmd,
                    depth_image,
                    &mut self.depth_layout,
                    DEPTH_READ_ONLY,
                );
            }
            _ => {
                let views = resolve;
                let depth_image = self.targets.depth.image;
                transition_depth(
                    device,
                    cmd,
                    depth_image,
                    &mut self.depth_layout,
                    DEPTH_ATTACHMENT,
                );
                begin_color(
                    device,
                    cmd,
                    &views,
                    Some(self.targets.depth.view),
                    extent,
                    false,
                );
                set_viewport(device, cmd, extent);
                self.draw_forward(slot, input, &color_pipes, device, cmd, 0.0);
                self.draw_forward(slot, input, &color_pipes, device, cmd, 1.0);
                unsafe { device.cmd_end_rendering(cmd) };
                // El trazado de reflejos, el SSR, el denoise y la sonda muestrean esta imagen.
                transition_depth(
                    device,
                    cmd,
                    depth_image,
                    &mut self.depth_layout,
                    DEPTH_READ_ONLY,
                );
            }
        }
        Ok(())
    }

    pub fn draw_forward(
        &self,
        slot: usize,
        input: &FrameInput<'_>,
        pipes: &Pipes,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
        pass_kind: f32,
    ) {
        let pipeline = if pass_kind < 0.5 {
            pipes.forward
        } else {
            pipes.forward_blend
        };
        let skinned = if pass_kind < 0.5 {
            pipes.skinned
        } else {
            pipes.skinned_blend
        };
        let push = push_bytes(0, pass_kind);
        let static_batches = if pass_kind < 0.5 {
            input.static_batches
        } else {
            input.static_transparent_batches
        };
        let skinned_batches = if pass_kind < 0.5 {
            input.skinned_batches
        } else {
            input.skinned_transparent_batches
        };
        unsafe {
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            device.cmd_push_constants(
                cmd,
                self.layouts[0],
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                &push,
            );
        }
        let offsets = if pass_kind < 0.5 {
            &self.static_offsets
        } else {
            &self.static_transparent_offsets
        };
        // El set de albedo se enlaza por tramos consecutivos del array de origen:
        // los lotes estándar siguen usando `sets.albedo` y los de bloque cambian
        // al set del principal o del intermedio.
        let maps = if input.maps_in_mid {
            self.sets.mid_maps[slot]
        } else {
            self.sets.maps[slot]
        };
        let mut start = 0;
        while start < static_batches.len() {
            let albedo = static_batches[start].albedo;
            let mut end = start + 1;
            while end < static_batches.len() && static_batches[end].albedo == albedo {
                end += 1;
            }
            let albedo = match albedo {
                crate::engine3d::texture::AlbedoArray::Main => self.sets.model_albedo[slot],
                crate::engine3d::texture::AlbedoArray::Mid => self.sets.mid_albedo[slot],
                crate::engine3d::texture::AlbedoArray::Standard => self.sets.albedo[slot],
            };
            unsafe {
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layouts[0],
                    0,
                    &[
                        self.sets.scene[slot],
                        albedo,
                        self.sets.empty,
                        self.sets.probe[slot],
                        maps,
                    ],
                    &[],
                );
            }
            self.draw_indexed(
                slot,
                static_batches[start..end].iter().map(|batch| {
                    (
                        batch.vertex,
                        batch.index,
                        batch.index_count,
                        batch.instance_count,
                    )
                }),
                &offsets[start..end],
                device,
                cmd,
            );
            start = end;
        }
        unsafe {
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, skinned);
        }
        // Un solo push para todo el pase: la base de paleta viaja por instancia
        // (location 16) y solo `pass_kind` es común a todos los draws.
        let push = push_bytes(0, pass_kind);
        unsafe {
            device.cmd_push_constants(
                cmd,
                self.layouts[1],
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                &push,
            );
        }
        let skinned_offsets = if pass_kind < 0.5 {
            &self.skinned_offsets
        } else {
            &self.skinned_transparent_offsets
        };
        let mut bound_albedo: Option<crate::engine3d::texture::AlbedoArray> = None;
        for (index, batch) in skinned_batches.iter().enumerate() {
            if bound_albedo != Some(batch.albedo) {
                let albedo = match batch.albedo {
                    crate::engine3d::texture::AlbedoArray::Main => self.sets.model_albedo[slot],
                    crate::engine3d::texture::AlbedoArray::Mid => self.sets.mid_albedo[slot],
                    crate::engine3d::texture::AlbedoArray::Standard => self.sets.albedo[slot],
                };
                unsafe {
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.layouts[1],
                        0,
                        &[
                            self.sets.scene[slot],
                            albedo,
                            self.sets.joints[slot],
                            self.sets.probe[slot],
                            maps,
                        ],
                        &[],
                    );
                }
                bound_albedo = Some(batch.albedo);
            }
            let offset = skinned_offsets.get(index).copied().unwrap_or(0);
            draw_one(
                device,
                cmd,
                batch.vertex,
                batch.index,
                batch.index_count,
                batch.instance_count,
                &self.instances[slot],
                offset,
            );
        }
    }

    pub fn draw_indexed<'a>(
        &self,
        slot: usize,
        batches: impl Iterator<Item = (&'a GpuBuffer, &'a GpuBuffer, u32, u32)>,
        offsets: &[u64],
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) {
        for (index, (vertex, index_buffer, index_count, instance_count)) in batches.enumerate() {
            let offset = offsets.get(index).copied().unwrap_or(0);
            draw_one(
                device,
                cmd,
                vertex,
                index_buffer,
                index_count,
                instance_count,
                &self.instances[slot],
                offset,
            );
        }
    }
}

/// Plan de empaquetado de instancias: deduplica por puntero de respaldo
/// (el `longest` gana para prefijos compartidos) y calcula offsets con la
/// misma alineación de 256 B que la versión `Vec`. El llamador crece el
/// buffer de destino a `total` ANTES de [`Self::write_into`], que copia cada
/// slice una sola vez directo en la memoria mapeada (sin segundo pase).
struct SlicePack<'a> {
    slices: Vec<&'a [u8]>,
    offsets: std::collections::HashMap<usize, u64>,
    total: usize,
}

impl SlicePack<'_> {
    fn write_into(&self, dst: &mut [u8]) {
        assert!(
            dst.len() >= self.total,
            "dst menor que el plan ({})",
            self.total
        );
        let mut cursor = 0usize;
        for slice in &self.slices {
            let offset = align_up(cursor as u32, 256) as usize;
            dst[cursor..offset].fill(0);
            dst[offset..offset + slice.len()].copy_from_slice(slice);
            cursor = offset + slice.len();
        }
    }
}

fn plan_unique_slices<'a>(slices: impl IntoIterator<Item = &'a [u8]>) -> SlicePack<'a> {
    let mut longest: std::collections::HashMap<usize, &'a [u8]> = std::collections::HashMap::new();
    let mut order = Vec::new();
    for slice in slices {
        if slice.is_empty() {
            continue;
        }
        let key = slice.as_ptr() as usize;
        match longest.get(&key) {
            Some(old) if old.len() >= slice.len() => {}
            Some(_) => {
                longest.insert(key, slice);
            }
            None => {
                longest.insert(key, slice);
                order.push(key);
            }
        }
    }
    let mut unique = Vec::with_capacity(order.len());
    let mut offsets = std::collections::HashMap::new();
    let mut total = 0usize;
    for key in order {
        let Some(slice) = longest.get(&key).copied() else {
            continue;
        };
        let offset = align_up(total as u32, 256) as u64;
        offsets.insert(key, offset);
        total = offset as usize + slice.len();
        unique.push(slice);
    }
    SlicePack {
        slices: unique,
        offsets,
        total,
    }
}

/// Escribe la base de paleta de cada instancia en su campo `joint_base`
/// (offset 160 de `SkinnedInstanceData`) dentro de los bytes ya empaquetados.
/// Paleta vacía o ausente del plan → base 0, igual que el antiguo push por draw.
fn patch_joint_bases(
    dst: &mut [u8],
    batch_offset: u64,
    palettes: &[&[[[f32; 4]; 4]]],
    bases: &std::collections::HashMap<usize, u32>,
) {
    use crate::engine3d::mesh::SkinnedInstanceData;
    let stride = std::mem::size_of::<SkinnedInstanceData>();
    let joint_at = std::mem::offset_of!(SkinnedInstanceData, joint_base);
    for (index, palette) in palettes.iter().enumerate() {
        let base = if palette.is_empty() {
            0
        } else {
            bases
                .get(&(palette.as_ptr() as usize))
                .copied()
                .unwrap_or(0)
        };
        let at = batch_offset as usize + index * stride + joint_at;
        dst[at..at + 4].copy_from_slice(&base.to_le_bytes());
    }
}

fn slice_offset(offsets: &std::collections::HashMap<usize, u64>, slice: &[u8]) -> u64 {
    if slice.is_empty() {
        0
    } else {
        offsets
            .get(&(slice.as_ptr() as usize))
            .copied()
            .unwrap_or(0)
    }
}

/// Plan de empaquetado de paletas: una copia en bloque por paleta única
/// (el bucle por columna dominaba `prepare_uploads` en builds debug). Las
/// bases van en unidades de matriz (64 B) y los bytes resultantes son
/// idénticos a la versión `Vec`, columna a columna. El llamador crece el
/// buffer de destino a `total` antes de [`Self::write_into`].
struct PalettePack<'a> {
    palettes: Vec<&'a [[[f32; 4]; 4]]>,
    bases: std::collections::HashMap<usize, u32>,
    total: usize,
}

impl PalettePack<'_> {
    fn write_into(&self, dst: &mut [u8]) {
        assert!(
            dst.len() >= self.total,
            "dst menor que el plan ({})",
            self.total
        );
        let mut cursor = 0usize;
        for palette in &self.palettes {
            let bytes = bytemuck::cast_slice(palette);
            dst[cursor..cursor + bytes.len()].copy_from_slice(bytes);
            cursor += bytes.len();
        }
    }
}

fn plan_unique_palettes<'a>(
    palettes: impl IntoIterator<Item = &'a [[[f32; 4]; 4]]>,
) -> PalettePack<'a> {
    let mut unique: Vec<&'a [[[f32; 4]; 4]]> = Vec::new();
    let mut bases = std::collections::HashMap::new();
    let mut total = 0usize;
    for palette in palettes {
        if palette.is_empty() {
            continue;
        }
        let key = palette.as_ptr() as usize;
        if bases.contains_key(&key) {
            continue;
        }
        let base = (total / 64) as u32;
        bases.insert(key, base);
        total += palette.len() * 64;
        unique.push(palette);
    }
    PalettePack {
        palettes: unique,
        bases,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_unique_slices_reuses_prefix_of_longer_backing() {
        let data = [1u8, 2, 3, 4, 5, 6];
        let full = &data[..];
        let prefix = &data[..2];
        let plan = plan_unique_slices([prefix, full]);
        assert_eq!(
            slice_offset(&plan.offsets, prefix),
            slice_offset(&plan.offsets, full)
        );
        assert_eq!(plan.offsets.len(), 1);
        assert_eq!(plan.total, 6);
        let mut bytes = vec![0u8; plan.total];
        plan.write_into(&mut bytes);
        assert!(bytes.windows(6).any(|window| window == full));
    }

    #[test]
    fn slice_pack_aligns_each_slice_to_256_and_zeroes_padding() {
        // Bytes idénticos a la versión `Vec`: cada slice arranca en un
        // múltiplo de 256 con el relleno a cero, aunque el dst traiga basura.
        let a = [1u8; 3];
        let b = [2u8; 5];
        let plan = plan_unique_slices([&a[..], &b[..]]);
        assert_eq!(plan.total, 256 + 5);
        let mut dst = vec![0xffu8; plan.total];
        plan.write_into(&mut dst);
        assert_eq!(&dst[..3], &a);
        assert!(dst[3..256].iter().all(|v| *v == 0));
        assert_eq!(&dst[256..], &b);
        assert_eq!(slice_offset(&plan.offsets, &b), 256);
    }

    #[test]
    fn pack_unique_palettes_reuses_same_pointer() {
        let palette = [[[1.0f32; 4]; 4]; 2];
        let plan = plan_unique_palettes([&palette[..], &palette[..]]);
        assert_eq!(plan.bases.len(), 1);
        assert_eq!(plan.total, 2 * 64);
        let mut joints = vec![0u8; plan.total];
        plan.write_into(&mut joints);
        assert_eq!(
            joints.as_slice(),
            bytemuck::cast_slice::<[[f32; 4]; 4], u8>(&palette[..])
        );
    }

    #[test]
    fn patch_joint_bases_writes_each_instance_base_at_its_stride() {
        use crate::engine3d::mesh::SkinnedInstanceData;
        let a = [[[1.0f32; 4]; 4]; 2];
        let b = [[[2.0f32; 4]; 4]; 1];
        let bases = std::collections::HashMap::from([
            (a.as_ptr() as usize, 5u32),
            (b.as_ptr() as usize, 9u32),
        ]);
        let stride = std::mem::size_of::<SkinnedInstanceData>();
        let joint_at = std::mem::offset_of!(SkinnedInstanceData, joint_base);
        let mut dst = vec![0u8; 256 + 3 * stride];
        patch_joint_bases(&mut dst, 256, &[&a[..], &b[..], &[][..]], &bases);
        let read = |i: usize| {
            u32::from_le_bytes(
                dst[256 + i * stride + joint_at..256 + i * stride + joint_at + 4]
                    .try_into()
                    .unwrap(),
            )
        };
        assert_eq!(read(0), 5);
        assert_eq!(read(1), 9);
        // Paleta vacía → base 0 (mismo fallback que el push por draw antiguo).
        assert_eq!(read(2), 0);
    }

    #[test]
    fn pack_unique_palettes_copies_sliced_palettes_in_order() {
        // Los batches suben solo el prefijo usado (`palette_slice`); el
        // empaquetado debe dejar las bases en unidades de matriz (64 B)
        // contando ese prefijo, no la capacidad de 512 del respaldo.
        let full = [[[7.0f32; 4]; 4]; 4];
        let other = [[[9.0f32; 4]; 4]; 1];
        let plan = plan_unique_palettes([&full[..2], &other[..], &full[..2]]);
        assert_eq!(plan.bases.len(), 2);
        assert_eq!(plan.bases[&(full.as_ptr() as usize)], 0);
        assert_eq!(plan.bases[&(other.as_ptr() as usize)], 2);
        assert_eq!(plan.total, 3 * 64);
        let mut joints = vec![0u8; plan.total];
        plan.write_into(&mut joints);
        let mut expected: Vec<u8> = bytemuck::cast_slice(&full[..2]).to_vec();
        expected.extend_from_slice(bytemuck::cast_slice(&other[..]));
        assert_eq!(joints, expected);
    }
}
