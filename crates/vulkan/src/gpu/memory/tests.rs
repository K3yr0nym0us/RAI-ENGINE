use super::mip_chain::{
    MipChainStep, RgbaUploadStep, block_staging_plan, mip_chain_steps, rgba_upload_and_chain_plan,
};
use ash::vk;

fn whole_layer(step: &MipChainStep) -> bool {
    matches!(step, MipChainStep::Barrier { level: None, .. })
}

#[test]
fn rgba_upload_and_mip_chain_share_one_submit_plan() {
    // La subida va primero y vuelve a GENERAL antes de la cadena: el primer
    // paso de `mip_chain_steps` da la capa entera por GENERAL.
    let plan = rgba_upload_and_chain_plan(4);
    assert_eq!(
        &plan[..3],
        &[
            RgbaUploadStep::UploadStart,
            RgbaUploadStep::Copy,
            RgbaUploadStep::UploadEnd,
        ]
    );
    assert_eq!(plan.len(), 3 + mip_chain_steps(4).len());
    assert_eq!(
        plan[3],
        RgbaUploadStep::Chain(MipChainStep::Barrier {
            level: None,
            old_layout: vk::ImageLayout::GENERAL,
            new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
            dst_access: vk::AccessFlags::TRANSFER_READ,
        })
    );
    // El mismo submit deja la capa en GENERAL para el shader.
    assert!(matches!(
        plan.last(),
        Some(RgbaUploadStep::Chain(MipChainStep::Barrier {
            old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            new_layout: vk::ImageLayout::GENERAL,
            ..
        }))
    ));
    // Una capa sin mips no graba cadena, pero sí la subida.
    assert_eq!(
        rgba_upload_and_chain_plan(1),
        vec![
            RgbaUploadStep::UploadStart,
            RgbaUploadStep::Copy,
            RgbaUploadStep::UploadEnd
        ]
    );
}

#[test]
fn mip_chain_barriers_wrap_every_blit_in_order() {
    let steps = mip_chain_steps(4);
    // Una barrera de capa entera al principio, tres pasos por nivel (destino,
    // blit, vuelta a fuente) y otra de capa entera al final.
    assert_eq!(steps.len(), 2 + 3 * 3);

    assert_eq!(
        steps[0],
        MipChainStep::Barrier {
            level: None,
            old_layout: vk::ImageLayout::GENERAL,
            new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
            dst_access: vk::AccessFlags::TRANSFER_READ,
        }
    );
    assert_eq!(
        steps.last(),
        Some(&MipChainStep::Barrier {
            level: None,
            old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            new_layout: vk::ImageLayout::GENERAL,
            src_stage: vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::FRAGMENT_SHADER,
            src_access: vk::AccessFlags::TRANSFER_READ,
            dst_access: vk::AccessFlags::SHADER_READ,
        })
    );

    for (mip, group) in steps[1..steps.len() - 1].chunks(3).enumerate() {
        let mip = mip as u32;
        assert_eq!(
            group[0],
            MipChainStep::Barrier {
                level: Some(mip + 1),
                old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                new_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                src_stage: vk::PipelineStageFlags::TRANSFER,
                dst_stage: vk::PipelineStageFlags::TRANSFER,
                src_access: vk::AccessFlags::TRANSFER_READ,
                dst_access: vk::AccessFlags::TRANSFER_WRITE,
            },
            "el nivel {} debe ser destino antes del blit",
            mip + 1
        );
        assert_eq!(group[1], MipChainStep::Blit { mip });
        assert_eq!(
            group[2],
            MipChainStep::Barrier {
                level: Some(mip + 1),
                old_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                src_stage: vk::PipelineStageFlags::TRANSFER,
                dst_stage: vk::PipelineStageFlags::TRANSFER,
                src_access: vk::AccessFlags::TRANSFER_WRITE,
                dst_access: vk::AccessFlags::TRANSFER_READ,
            },
            "el nivel {} es la fuente del siguiente blit",
            mip + 1
        );
    }
}

#[test]
fn mip_chain_leaves_the_layer_in_general_for_the_shader() {
    for levels in [2u32, 3, 11, 13] {
        let steps = mip_chain_steps(levels);
        assert!(steps.iter().filter(|step| whole_layer(step)).count() == 2);
        assert_eq!(steps.len(), 2 + 3 * (levels as usize - 1));
        assert!(
            matches!(steps.last(), Some(MipChainStep::Barrier { new_layout, dst_access, .. })
            if *new_layout == vk::ImageLayout::GENERAL
                && dst_access.contains(vk::AccessFlags::SHADER_READ))
        );
    }
    // Sin niveles no hay nada que grabar (una capa sin mips no se toca).
    assert!(mip_chain_steps(0).is_empty());
    assert!(mip_chain_steps(1).is_empty());
}

#[test]
fn block_staging_plan_aligns_each_level_and_shares_offsets_between_layers() {
    let mip0 = vec![0u8; 16];
    let mip1 = vec![0u8; 16];
    let mips: Vec<(u32, u32, &[u8])> = vec![(4, 4, &mip0), (4, 4, &mip1)];
    let (total, plan) = block_staging_plan(&mips, 16).expect("plan");
    assert_eq!(plan.len(), 2);
    // El staging usa el mismo offset para todas las capas: un único buffer
    // sirve para el relleno de N capas con una sola copia por capa.
    assert_eq!(plan[0], (0, 16));
    assert_eq!(plan[1], (16, 16));
    assert_eq!(total, 32);

    let (total, plan) = block_staging_plan(&mips, 64).expect("plan alineado");
    assert_eq!(plan, vec![(0, 16), (64, 16)]);
    assert_eq!(total, 80);
}

#[test]
fn block_staging_plan_rejects_broken_chains() {
    let blocks = vec![0u8; 16];
    // Lado que no es múltiplo del bloque (BC7 y BC5 son 4×4).
    let odd: Vec<(u32, u32, &[u8])> = vec![(6, 4, &blocks)];
    assert!(block_staging_plan(&odd, 16).is_err());
    // Cadena incompleta: 8×8 son cuatro bloques de 16 B.
    let short: Vec<(u32, u32, &[u8])> = vec![(8, 8, &blocks)];
    assert!(block_staging_plan(&short, 16).is_err());
}
