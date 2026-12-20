use super::super::*;

pub(super) fn align_up(value: usize, align: usize) -> usize {
    value.div_ceil(align) * align
}

/// Imagen y rango (capa y niveles) cuya cadena de mips se graba. Junta los
/// parámetros que antes viajaban sueltos para que grabar un paso no acumule
/// argumentos.
#[derive(Clone, Copy, Debug)]
pub(super) struct MipChainLayer {
    pub(super) image: vk::Image,
    pub(super) aspect: vk::ImageAspectFlags,
    pub(super) extent: vk::Extent2D,
    pub(super) levels: u32,
    pub(super) layer: u32,
}

/// Paso de la grabación de una cadena de mips: una barrera (de toda la capa o de
/// un nivel) o el blit de un nivel al siguiente. Se separa de la grabación para
/// poder comprobar el orden sin device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MipChainStep {
    Barrier {
        /// `None` = toda la capa (todos los niveles).
        level: Option<u32>,
        old_layout: vk::ImageLayout,
        new_layout: vk::ImageLayout,
        src_stage: vk::PipelineStageFlags,
        dst_stage: vk::PipelineStageFlags,
        src_access: vk::AccessFlags,
        dst_access: vk::AccessFlags,
    },
    /// Blit del nivel `mip` al `mip + 1` de la misma capa.
    Blit { mip: u32 },
}

/// Plan de barreras y blits de una cadena de mips, en el orden en que se graban:
/// la capa entera sale de `GENERAL` a `TRANSFER_SRC`, cada nivel destino va a
/// `TRANSFER_DST`, se blitea y vuelve a ser fuente del siguiente, y al final la
/// capa vuelve a `GENERAL` para el shader.
pub(super) fn mip_chain_steps(levels: u32) -> Vec<MipChainStep> {
    if levels <= 1 {
        return Vec::new();
    }
    let per_level = (levels as usize - 1) * 3;
    let mut steps = Vec::with_capacity(per_level + 2);
    steps.push(MipChainStep::Barrier {
        level: None,
        old_layout: vk::ImageLayout::GENERAL,
        new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER,
        dst_stage: vk::PipelineStageFlags::TRANSFER,
        src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
        dst_access: vk::AccessFlags::TRANSFER_READ,
    });
    for mip in 0..levels - 1 {
        steps.push(MipChainStep::Barrier {
            level: Some(mip + 1),
            old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            new_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            src_stage: vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::TRANSFER_READ,
            dst_access: vk::AccessFlags::TRANSFER_WRITE,
        });
        steps.push(MipChainStep::Blit { mip });
        steps.push(MipChainStep::Barrier {
            level: Some(mip + 1),
            old_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            src_stage: vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::TRANSFER_WRITE,
            dst_access: vk::AccessFlags::TRANSFER_READ,
        });
    }
    steps.push(MipChainStep::Barrier {
        level: None,
        old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        new_layout: vk::ImageLayout::GENERAL,
        src_stage: vk::PipelineStageFlags::TRANSFER,
        dst_stage: vk::PipelineStageFlags::FRAGMENT_SHADER,
        src_access: vk::AccessFlags::TRANSFER_READ,
        dst_access: vk::AccessFlags::SHADER_READ,
    });
    steps
}

/// Pasos del camino combinado de una capa RGBA: subir sus mips y regenerar la
/// cadena en el mismo command buffer (un solo submit). El rango subido vuelve a
/// `GENERAL` para que el plan de la cadena, que da la capa entera por `GENERAL`,
/// encaje sin casos especiales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RgbaUploadStep {
    /// El rango subido sale de `GENERAL` hacia `TRANSFER_DST`.
    UploadStart,
    /// Copia del staging a la imagen.
    Copy,
    /// El rango vuelve a `GENERAL`, el layout que espera la cadena de mips.
    UploadEnd,
    /// Un paso del plan de `mip_chain_steps`.
    Chain(MipChainStep),
}

/// Plan del submit único: subida primero y cadena de mips después.
pub(super) fn rgba_upload_and_chain_plan(levels: u32) -> Vec<RgbaUploadStep> {
    let mut plan = Vec::with_capacity(3 + mip_chain_steps(levels).len());
    plan.push(RgbaUploadStep::UploadStart);
    plan.push(RgbaUploadStep::Copy);
    plan.push(RgbaUploadStep::UploadEnd);
    plan.extend(
        mip_chain_steps(levels)
            .into_iter()
            .map(RgbaUploadStep::Chain),
    );
    plan
}

/// Graba en un command buffer ya abierto los mips 1..N de una capa.
pub(super) fn record_mip_chain_cmd(
    device: &ash::Device,
    command: vk::CommandBuffer,
    target: MipChainLayer,
) {
    for step in mip_chain_steps(target.levels) {
        record_mip_chain_step(device, command, target, step);
    }
}

/// Un único paso del plan de mips (barrera o blit).
pub(super) fn record_mip_chain_step(
    device: &ash::Device,
    command: vk::CommandBuffer,
    target: MipChainLayer,
    step: MipChainStep,
) {
    let MipChainLayer {
        image,
        aspect,
        extent,
        levels,
        layer,
    } = target;
    let (base_w, base_h) = (extent.width, extent.height);
    match step {
        MipChainStep::Barrier {
            level,
            old_layout,
            new_layout,
            src_stage,
            dst_stage,
            src_access,
            dst_access,
        } => {
            let range = match level {
                None => vk::ImageSubresourceRange {
                    aspect_mask: aspect,
                    base_mip_level: 0,
                    level_count: levels,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                Some(mip) => vk::ImageSubresourceRange {
                    aspect_mask: aspect,
                    base_mip_level: mip,
                    level_count: 1,
                    base_array_layer: layer,
                    layer_count: 1,
                },
            };
            cmd_image_barrier_subresource(
                device, command, image, range, old_layout, new_layout, src_stage, dst_stage,
                src_access, dst_access,
            );
        }
        MipChainStep::Blit { mip } => {
            let blit = vk::ImageBlit {
                src_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: aspect,
                    mip_level: mip,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                src_offsets: [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: (base_w >> mip).max(1) as i32,
                        y: (base_h >> mip).max(1) as i32,
                        z: 1,
                    },
                ],
                dst_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: aspect,
                    mip_level: mip + 1,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                dst_offsets: [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: (base_w >> (mip + 1)).max(1) as i32,
                        y: (base_h >> (mip + 1)).max(1) as i32,
                        z: 1,
                    },
                ],
            };
            unsafe {
                device.cmd_blit_image(
                    command,
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }
        }
    }
}

/// Plan del staging de una cadena de bloques: `(bytes totales, [(offset,
/// bytes)])` por nivel, con cada offset alineado a
/// `optimal_buffer_copy_offset_alignment`. Valida que los dos ejes del nivel sean
/// múltiplos del bloque y que la cadena venga completa.
pub(super) fn block_staging_plan(
    mips: &[(u32, u32, &[u8])],
    offset_align: usize,
) -> Result<(usize, Vec<(usize, usize)>), VulkanError> {
    let mut total = 0usize;
    let mut plan = Vec::with_capacity(mips.len());
    for (level, &(width, height, blocks)) in mips.iter().enumerate() {
        if width == 0 || height == 0 || !width.is_multiple_of(4) || !height.is_multiple_of(4) {
            return Err(VulkanError::new(format!(
                "mip comprimido {width}×{height}: los dos ejes deben ser múltiplos de 4"
            )));
        }
        let row_bytes = (width as usize / 4) * 16;
        let needed = row_bytes * (height as usize / 4);
        if blocks.len() < needed {
            return Err(VulkanError::new(format!(
                "mip comprimido {level} incompleto: {} bytes, se esperaban {needed}",
                blocks.len()
            )));
        }
        let offset = align_up(total, offset_align);
        total = offset
            .checked_add(needed)
            .ok_or_else(|| VulkanError::new("staging de bloques desbordado".to_string()))?;
        plan.push((offset, needed));
    }
    Ok((total, plan))
}

/// Barrera de imagen acotada a un rango explícito: el helper de `gpu/mod.rs` siempre
/// empieza en mip 0 y capa 0, aquí hace falta escribir una sola capa del array.
pub(super) fn cmd_image_barrier_subresource(
    device: &ash::Device,
    command: vk::CommandBuffer,
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) {
    let barrier = super::super::image_memory_barrier2(
        image, range, old_layout, new_layout, src_stage, dst_stage, src_access, dst_access,
    );
    let barriers = [barrier];
    let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
    unsafe {
        device.cmd_pipeline_barrier2(command, &dependency);
    }
}
