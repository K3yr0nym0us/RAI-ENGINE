use std::collections::{HashMap, HashSet};

use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::config_3d::static_model_cache::{
    CachedStaticModelPart, play_character_base_key,
};
use crate::engine3d::ecs::StaticModelPart;
use crate::engine3d::engine::State;
use crate::engine3d::texture::MaterialTextureKind;

/// Ranura de textura de un material. El cambio de tier re-sube las cinco: un
/// modelo con albedo en 1K y normal map en 4K tiene capas en arrays distintos y
/// cada una se rellena (o reescala) por separado.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum MaterialSlot {
    Base,
    MetallicRoughness,
    Occlusion,
    Emissive,
    Normal,
}

impl MaterialSlot {
    /// Sufijo de la clave de caché (`{model}::mat{N}` + sufijo).
    pub(super) fn key_suffix(self) -> &'static str {
        match self {
            Self::Base => "",
            Self::MetallicRoughness => "::mr",
            Self::Occlusion => "::ao",
            Self::Emissive => "::emissive",
            Self::Normal => "::normal",
        }
    }

    /// Array de la ranura cuando es hi-res: los normales van a BC5.
    pub(super) fn kind(self) -> MaterialTextureKind {
        match self {
            Self::Normal => MaterialTextureKind::Normal,
            Self::Base | Self::MetallicRoughness | Self::Occlusion | Self::Emissive => {
                MaterialTextureKind::Color
            }
        }
    }

    fn from_suffix(suffix: &str) -> Option<Self> {
        match suffix {
            "" => Some(Self::Base),
            "mr" => Some(Self::MetallicRoughness),
            "ao" => Some(Self::Occlusion),
            "emissive" => Some(Self::Emissive),
            "normal" => Some(Self::Normal),
            _ => None,
        }
    }
}

/// Textura de una ranura dentro de la parte cargada del `.raiasset`.
pub(super) fn material_slot_texture(
    part: &crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart,
    slot: MaterialSlot,
) -> Option<&std::sync::Arc<MaterialTextureCpu>> {
    match slot {
        MaterialSlot::Base => Some(&part.texture),
        MaterialSlot::MetallicRoughness => part.metallic_roughness_texture.as_ref(),
        MaterialSlot::Occlusion => part.occlusion_texture.as_ref(),
        MaterialSlot::Emissive => part.emissive_texture.as_ref(),
        MaterialSlot::Normal => part.normal_texture.as_ref(),
    }
}

/// Descompone una clave de caché `{model}::mat{N}[::ranura]`. `None` si la clave
/// no es de un material de `model`: los mapas (`::mr`, `::ao`, `::emissive`,
/// `::normal`) también cuentan como capas del tier.
pub(super) fn parse_material_slot_key(key: &str, model: &str) -> Option<(u32, MaterialSlot)> {
    let (owner, material, slot) = parse_any_material_slot_key(key)?;
    (owner == model).then_some((material, slot))
}

/// Descompone cualquier clave `{model}::mat{N}[::ranura]` en sus tres partes.
/// `None` si la clave no es de una ranura de material (texturas embebidas).
pub(super) fn parse_any_material_slot_key(key: &str) -> Option<(&str, u32, MaterialSlot)> {
    let (model, rest) = key.split_once("::mat")?;
    let (index, slot) = match rest.split_once("::") {
        Some((index, slot)) => (index, MaterialSlot::from_suffix(slot)?),
        None => (rest, MaterialSlot::Base),
    };
    Some((model, index.parse().ok()?, slot))
}

/// Orden de las cinco ranuras tal y como viajan en las piezas cacheadas.
pub(super) const MATERIAL_SLOT_ORDER: [MaterialSlot; 5] = [
    MaterialSlot::Base,
    MaterialSlot::MetallicRoughness,
    MaterialSlot::Occlusion,
    MaterialSlot::Emissive,
    MaterialSlot::Normal,
];

/// `tex_idx` de las cinco ranuras de una pieza cacheada del jugador.
pub(super) fn cached_part_slot_indices(part: &CachedStaticModelPart) -> [usize; 5] {
    [
        part.tex_idx,
        part.mr_tex_idx,
        part.ao_tex_idx,
        part.emissive_tex_idx,
        part.normal_tex_idx,
    ]
}

pub(super) fn set_cached_part_slot_index(
    part: &mut CachedStaticModelPart,
    slot: MaterialSlot,
    tex_idx: usize,
) {
    match slot {
        MaterialSlot::Base => part.tex_idx = tex_idx,
        MaterialSlot::MetallicRoughness => part.mr_tex_idx = tex_idx,
        MaterialSlot::Occlusion => part.ao_tex_idx = tex_idx,
        MaterialSlot::Emissive => part.emissive_tex_idx = tex_idx,
        MaterialSlot::Normal => part.normal_tex_idx = tex_idx,
    }
}

pub(super) fn set_static_part_slot_index(
    part: &mut StaticModelPart,
    slot: MaterialSlot,
    tex_idx: usize,
) {
    match slot {
        MaterialSlot::Base => part.tex_idx = tex_idx,
        MaterialSlot::MetallicRoughness => part.mr_tex_idx = tex_idx,
        MaterialSlot::Occlusion => part.ao_tex_idx = tex_idx,
        MaterialSlot::Emissive => part.emissive_tex_idx = tex_idx,
        MaterialSlot::Normal => part.normal_tex_idx = tex_idx,
    }
}

/// Capas nuevas de las cinco ranuras de una pieza del jugador tras re-subir el
/// tier. Solo devuelve `Some` en las ranuras cuya capa vieja fue reemplazada; el
/// albedo y los cuatro mapas siguen el mismo recambio.
pub(super) fn relinked_cached_part_layers(
    tex_indices: [usize; 5],
    tex_layers: &[crate::engine3d::texture::TextureLayer],
    remap: &HashMap<crate::engine3d::texture::TextureLayer, crate::engine3d::texture::TextureLayer>,
) -> [Option<crate::engine3d::texture::TextureLayer>; 5] {
    let mut layers = [None; 5];
    for (index, tex_idx) in tex_indices.into_iter().enumerate() {
        let Some(&old) = tex_layers.get(tex_idx) else {
            continue;
        };
        if let Some(&new) = remap.get(&old) {
            layers[index] = Some(new);
        }
    }
    layers
}

/// Resumen de depuración de una ranura: capa y lado efectivo del tier vivo.
pub(crate) fn slot_side_debug(state: &State, key: &str) -> String {
    match state.texture_path_layers.get(key) {
        Some(&layer) => format!(
            "{layer} ({}px)",
            state
                .texture_cache_effective_side
                .get(key)
                .copied()
                .unwrap_or(0)
        ),
        None => "sin capa".to_string(),
    }
}

/// `model_id`s del jugador que entran en el repack del tier: su variante
/// `::play_character` ya está en GPU o su reemplazo sigue en cola. Se devuelve la
/// clave real del modelo (sin el sufijo de la variante), que es con la que se
/// cachean las capas `{model}::mat{N}`.
pub(super) fn play_character_model_ids<'a>(
    has_player: bool,
    cached_keys: impl IntoIterator<Item = &'a str>,
    pending_model: Option<&str>,
) -> HashSet<String> {
    let mut models = HashSet::new();
    if !has_player {
        return models;
    }
    for key in cached_keys {
        if let Some(model) = play_character_base_key(key) {
            models.insert(model.to_string());
        }
    }
    if let Some(model) = pending_model {
        models.insert(model.to_string());
    }
    models
}
