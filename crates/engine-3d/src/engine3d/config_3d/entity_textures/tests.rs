use std::collections::HashMap;

use crate::engine3d::config_3d::static_model_cache::CachedStaticModelPart;
use crate::engine3d::texture::MaterialTextureKind;

use super::job::{
    DeferredEntityRefresh, DeferredRelink, RelinkStep, TerrainTierQueue, repack_job_completed,
    tier_job_can_finish,
};
use super::slots::{
    MATERIAL_SLOT_ORDER, MaterialSlot, cached_part_slot_indices, parse_material_slot_key,
    play_character_model_ids, relinked_cached_part_layers, set_cached_part_slot_index,
};

#[test]
fn deferred_refresh_is_armed_once_and_applies_each_entity_exactly_once() {
    let mut refresh = DeferredEntityRefresh::default();
    refresh.arm([(1, 256), (2, 512)]);
    // Un segundo armado (job reemplazado antes de arrancar) no duplica el
    // trabajo: el refresh se ejecuta una sola vez.
    refresh.arm([(1, 256), (2, 512), (3, 1024)]);
    assert_eq!(refresh.pending.len(), 2);
    assert!(!refresh.is_done());

    let mut seen = Vec::new();
    while let Some(entry) = refresh.take() {
        refresh.record_applied(false);
        seen.push(entry);
    }
    assert_eq!(seen, vec![(1, 256), (2, 512)]);
    assert_eq!(refresh.applied, 2);
    assert!(refresh.is_done());
    assert_eq!(refresh.take(), None);
    // Ya terminado, un nuevo armado tampoco lo reabre.
    refresh.arm([(4, 2048)]);
    assert!(refresh.is_done());
}

#[test]
fn tier_change_without_repack_still_refreshes_the_entities() {
    // Repack sin modelos: el job cierra en la primera vuelta…
    assert!(repack_job_completed(true, 0, false));
    // …pero el refresh sigue armado y aplica cada entidad exactamente una
    // vez, sin depender de que hubiera texturas que re-subir.
    let mut refresh = DeferredEntityRefresh::default();
    refresh.arm([(7, 512), (9, 1024)]);
    assert!(!refresh.is_done());
    assert_eq!(refresh.take(), Some((7, 512)));
    refresh.record_applied(true);
    assert_eq!(refresh.take(), Some((9, 1024)));
    refresh.record_applied(false);
    assert!(refresh.is_done());
    assert_eq!(refresh.applied, 2);
    assert_eq!(refresh.uncovered, 1);
}

#[test]
fn material_slot_keys_map_to_their_layer_semantics() {
    let model = "model_demo";
    assert_eq!(
        parse_material_slot_key("model_demo::mat3", model),
        Some((3, MaterialSlot::Base))
    );
    assert_eq!(
        parse_material_slot_key("model_demo::mat0::mr", model),
        Some((0, MaterialSlot::MetallicRoughness))
    );
    assert_eq!(
        parse_material_slot_key("model_demo::mat0::ao", model),
        Some((0, MaterialSlot::Occlusion))
    );
    assert_eq!(
        parse_material_slot_key("model_demo::mat1::emissive", model),
        Some((1, MaterialSlot::Emissive))
    );
    assert_eq!(
        parse_material_slot_key("model_demo::mat1::normal", model),
        Some((1, MaterialSlot::Normal))
    );
    // Una clave del modelo que no es de material (textura embebida del glTF).
    assert_eq!(parse_material_slot_key("model_demo#part2", model), None);
    // Ranura desconocida.
    assert_eq!(
        parse_material_slot_key("model_demo::mat0::desconocida", model),
        None
    );
    // Otro modelo con el mismo prefijo.
    assert_eq!(parse_material_slot_key("model_demo2::mat0", model), None);
}

#[test]
fn only_normal_maps_use_the_bc5_semantics() {
    assert_eq!(MaterialSlot::Normal.kind(), MaterialTextureKind::Normal);
    for slot in [
        MaterialSlot::Base,
        MaterialSlot::MetallicRoughness,
        MaterialSlot::Occlusion,
        MaterialSlot::Emissive,
    ] {
        assert_eq!(slot.kind(), MaterialTextureKind::Color);
    }
    assert_eq!(MaterialSlot::Base.key_suffix(), "");
    assert_eq!(MaterialSlot::MetallicRoughness.key_suffix(), "::mr");
    assert_eq!(MaterialSlot::Occlusion.key_suffix(), "::ao");
    assert_eq!(MaterialSlot::Emissive.key_suffix(), "::emissive");
    assert_eq!(MaterialSlot::Normal.key_suffix(), "::normal");
}

#[test]
fn repack_job_only_closes_when_no_texture_is_pending() {
    // El worker terminó pero queda una textura del modelo en curso: el job
    // sigue vivo (no se queda colgado ni se da por aplicado a medias).
    assert!(!repack_job_completed(true, 2, true));
    assert!(!repack_job_completed(true, 0, true));
    assert!(!repack_job_completed(false, 0, false));
    // Terminado: worker cerrado, sin texturas y sin modelo en curso.
    assert!(repack_job_completed(true, 0, false));
}

#[test]
fn tier_job_only_finishes_when_terrain_and_relink_queues_are_drained() {
    // El drenaje de TierApply/Repack (el bloqueo del selector) solo ocurre
    // al cerrar el job: mientras quede terreno por subir o un binding por
    // re-enlazar, cerrar es imposible aunque repack y refresh terminasen.
    assert!(!tier_job_can_finish(false, true, true, true));
    assert!(!tier_job_can_finish(true, false, true, true));
    assert!(!tier_job_can_finish(true, true, false, true));
    assert!(!tier_job_can_finish(true, true, true, false));
    assert!(tier_job_can_finish(true, true, true, true));
}

#[test]
fn terrain_queue_finishes_when_all_layers_arrive_including_failed_ones() {
    let mut queue = TerrainTierQueue::default();
    assert!(!queue.is_done(), "sin armar la fase no está terminada");
    queue.arm(7);
    // Un segundo armado no reabre ni duplica la espera.
    queue.arm(7);
    assert!(!queue.is_done());
    // Seis capas recibidas (una falló al prepararse: cuenta igual, su
    // capa conserva el contenido anterior y no bloquea el cierre).
    for _ in 0..6 {
        queue.record_received();
    }
    assert!(!queue.is_done());
    queue.record_received();
    assert!(queue.is_done());
}

#[test]
fn terrain_queue_skipped_or_disconnected_still_finishes() {
    // Sin base empaquetada o sin fotos junto al plugin no se lanza hilo:
    // la fase termina en el acto y el job puede cerrar.
    let mut skipped = TerrainTierQueue::default();
    skipped.skip();
    assert!(skipped.is_done());

    // El hilo murió a mitad de camino: lo que no llegó no bloquea nunca.
    let mut cut = TerrainTierQueue::default();
    cut.arm(7);
    cut.record_received();
    assert!(!cut.is_done());
    cut.finish_disconnected();
    assert!(cut.is_done());
}

#[test]
fn deferred_relink_applies_each_step_once_and_only_then_is_done() {
    // El re-enlace ya no recorre todos los bindings en un frame: se
    // consume paso a paso y solo al agotarlo el job puede cerrar.
    let mut relink = DeferredRelink::default();
    assert!(!relink.is_done());
    relink.arm([
        RelinkStep::Binding(1),
        RelinkStep::Binding(2),
        RelinkStep::PlayCharacter("model_p".to_string()),
    ]);
    // Un segundo armado (snapshot repetido) no duplica el trabajo.
    relink.arm([RelinkStep::Binding(3)]);
    assert!(!relink.is_done());
    assert_eq!(relink.take(), Some(RelinkStep::Binding(1)));
    assert!(!relink.is_done());
    assert_eq!(relink.take(), Some(RelinkStep::Binding(2)));
    assert!(!relink.is_done());
    assert_eq!(
        relink.take(),
        Some(RelinkStep::PlayCharacter("model_p".to_string()))
    );
    assert!(relink.is_done());
    assert_eq!(relink.take(), None);
}

fn cached_part_with_slots(slots: [usize; 5]) -> CachedStaticModelPart {
    CachedStaticModelPart {
        mesh_idx: 0,
        tex_idx: slots[0],
        mr_tex_idx: slots[1],
        ao_tex_idx: slots[2],
        emissive_tex_idx: slots[3],
        normal_tex_idx: slots[4],
        local_bounds: ([0.0; 3], [1.0; 3]),
        forward_xz: glam::Vec2::Y,
        roughness: 1.0,
        metallic: 0.0,
        ior: 0.0,
        base_color_factor: [1.0; 4],
        emissive_factor: [0.0; 3],
        normal_scale: 1.0,
        alpha_mode: 0,
        alpha_cutoff: 0.5,
    }
}

#[test]
fn player_cached_parts_follow_all_five_repacked_slots() {
    let tex_layers = [10, 11, 12, 13, 14];
    let remap: HashMap<u32, u32> = (10..15).zip(100..105).collect();
    let mut part = cached_part_with_slots([0, 1, 2, 3, 4]);

    let layers = relinked_cached_part_layers(cached_part_slot_indices(&part), &tex_layers, &remap);
    assert_eq!(
        layers,
        [Some(100), Some(101), Some(102), Some(103), Some(104)],
        "albedo, MR, AO, emisivo y normal deben seguir el recambio"
    );
    for (index, layer) in layers.into_iter().enumerate() {
        if let Some(layer) = layer {
            set_cached_part_slot_index(&mut part, MATERIAL_SLOT_ORDER[index], layer as usize);
        }
    }
    assert_eq!(cached_part_slot_indices(&part), [100, 101, 102, 103, 104]);

    // Una ranura ausente (`usize::MAX`) no se inventa.
    let missing = cached_part_with_slots([0, 1, 2, usize::MAX, 4]);
    let layers =
        relinked_cached_part_layers(cached_part_slot_indices(&missing), &tex_layers, &remap);
    assert_eq!(layers[3], None);
    assert_eq!(layers[0], Some(100));
}

#[test]
fn player_model_enters_repack_only_when_its_mesh_is_installed() {
    // Variante `::play_character` en GPU: el modelo real entra sin el sufijo.
    let models = play_character_model_ids(true, ["model_p", "model_jugador::play_character"], None);
    assert!(models.contains("model_jugador"));
    assert!(
        !models
            .iter()
            .any(|model| model.ends_with("::play_character"))
    );

    // Reemplazo en cola: también cuenta mientras espera la malla.
    let pending = play_character_model_ids(true, std::iter::empty(), Some("model_nuevo"));
    assert!(pending.contains("model_nuevo"));

    // Sin jugador no se añade nada aunque quede una variante cacheada.
    assert!(
        play_character_model_ids(
            false,
            ["model_jugador::play_character"],
            Some("model_nuevo")
        )
        .is_empty()
    );
}
