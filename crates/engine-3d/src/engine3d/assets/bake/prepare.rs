use std::path::Path;
use std::sync::Arc;

use rai_engine_core::assets::{
    BakeInput, BakeMeshPart, RAI_IMPORTER_VERSION, SourceExt, write_raiasset_atomic,
};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::{MaterialTextureCpu, ModelAsset};

use super::mesh::{part_to_bake, skinned_part_to_bake};
use super::texture::{TextureSemantic, collect_pending_textures, encode_tier_textures};

fn source_ext_from_path(path: &Path) -> SourceExt {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "gltf" => SourceExt::Gltf,
        "fbx" => SourceExt::Fbx,
        _ => SourceExt::Glb,
    }
}

fn category_to_u8(category: Option<&str>) -> u8 {
    match category {
        Some("character") => 0,
        Some("environment") => 1,
        _ => 2,
    }
}

/// Modelo preparado para hornear uno o varios tiers sin volver a parsearlo.
///
/// La malla, los materiales, el esqueleto y los clips se resuelven una vez; las
/// texturas quedan pendientes de codificar por tier. Así el tier activo se hornea
/// primero y los superiores después reutilizan las mismas cadenas de origen.
pub struct PreparedBake {
    /// Base sin texturas: todo lo que es idéntico entre tiers.
    template: BakeInput,
    pending: Vec<(Arc<MaterialTextureCpu>, TextureSemantic)>,
}

impl PreparedBake {
    pub fn new(
        source_path: &Path,
        category: Option<&str>,
        editor_parts: &[CpuModelMeshPart],
        play_parts: Option<&[CpuModelMeshPart]>,
        anim_asset: Option<&ModelAsset>,
    ) -> Self {
        let (source_size, source_mtime_secs) =
            super::super::registry::source_fingerprint(source_path);
        let (pending, materials) = collect_pending_textures(editor_parts, play_parts);

        let editor_bake: Vec<BakeMeshPart> = editor_parts
            .iter()
            .enumerate()
            .map(|(i, p)| part_to_bake(p, i as u16))
            .collect();

        let play_bake = play_parts.map(|parts| {
            parts
                .iter()
                .enumerate()
                .map(|(i, p)| part_to_bake(p, i as u16))
                .collect::<Vec<_>>()
        });

        let skinned_parts = anim_asset.map(|asset| {
            asset
                .parts
                .iter()
                .enumerate()
                .map(|(i, part)| {
                    skinned_part_to_bake(
                        &part.name,
                        part.material_index,
                        i as u16,
                        &part.mesh.vertices,
                        &part.mesh.indices,
                    )
                })
                .collect::<Vec<_>>()
        });

        let skeleton = anim_asset.map(|asset| rai_engine_core::assets::ImportedSkeleton {
            blob: super::super::model_asset_blob::serialize_skeleton(asset),
        });

        let clips = anim_asset
            .map(|asset| {
                asset
                    .clips
                    .iter()
                    .map(|clip| rai_engine_core::assets::ImportedAnimationClip {
                        name: clip.name.clone(),
                        duration_s: clip.duration_s,
                        fps: clip.fps,
                        blob: super::super::model_asset_blob::serialize_animation_clip(clip),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self {
            template: BakeInput {
                category: category_to_u8(category),
                source_ext: source_ext_from_path(source_path),
                source_size,
                source_mtime_secs,
                source_sha256: None,
                bake_tier: 0,
                textures: Vec::new(),
                materials,
                editor_parts: editor_bake,
                play_parts: play_bake,
                skinned_parts,
                skeleton,
                clips,
            },
            pending,
        }
    }

    /// Texturas distintas del modelo (una por material y canal).
    pub fn texture_count(&self) -> usize {
        self.pending.len()
    }

    /// Materiales del modelo.
    pub fn material_count(&self) -> usize {
        self.template.materials.len()
    }

    /// `BakeInput` con las cadenas recortadas a `tier` (`0` = cadena completa).
    pub fn input_for_tier(&self, tier: u16) -> BakeInput {
        let mut inputs = self.inputs_for_tiers(&[tier]);
        inputs.pop().expect("se pidió un tier")
    }

    /// Un `BakeInput` por tier. Las texturas de todos los tiers se comprimen en
    /// un solo recorrido paralelo (ver [`encode_tier_textures`]).
    pub fn inputs_for_tiers(&self, tiers: &[u16]) -> Vec<BakeInput> {
        encode_tier_textures(&self.pending, tiers)
            .into_iter()
            .zip(tiers.iter().copied())
            .map(|(textures, tier)| BakeInput {
                textures,
                bake_tier: tier,
                ..self.template.clone()
            })
            .collect()
    }

    /// Hornea `outputs` (`tier`, ruta) escribiendo un `.raiasset` por tier.
    /// Devuelve el resultado en el mismo orden que `outputs`.
    pub fn bake_tiers_to_disk(
        &self,
        outputs: &[(u16, std::path::PathBuf)],
    ) -> Vec<(u16, Result<(), String>)> {
        let tiers: Vec<u16> = outputs.iter().map(|(tier, _)| *tier).collect();
        // Todas las texturas se codifican en la misma pasada; la malla se clona
        // por tier solo al escribir ese tier, para no tener N copias a la vez.
        let encoded = encode_tier_textures(&self.pending, &tiers);
        outputs
            .iter()
            .zip(encoded)
            .map(|((tier, path), textures)| {
                let input = BakeInput {
                    textures,
                    bake_tier: *tier,
                    ..self.template.clone()
                };
                (*tier, bake_to_raiasset(path, &input))
            })
            .collect()
    }
}

/// Construye `BakeInput` desde el bundle de precarga CPU.
///
/// Conserva la cadena de mips completa: lo usan los assets empaquetados (jugador
/// y raptor), que deben servir a cualquier tier.
pub fn build_bake_input(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
) -> BakeInput {
    PreparedBake::new(source_path, category, editor_parts, play_parts, anim_asset).input_for_tier(0)
}

/// Bake de un único tier: las cadenas se recortan a `tier_side` y la cabecera
/// declara el tier horneado. Los niveles por encima no se comprimen ni se guardan.
pub fn build_bake_input_for_tier(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
    tier_side: u32,
) -> BakeInput {
    let tier = u16::try_from(tier_side).unwrap_or(u16::MAX);
    PreparedBake::new(source_path, category, editor_parts, play_parts, anim_asset)
        .input_for_tier(tier)
}

pub fn bake_to_raiasset(raiasset_path: &Path, input: &BakeInput) -> Result<(), String> {
    write_raiasset_atomic(raiasset_path, input).map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(raiasset_path)
        .map(|m| m.len())
        .unwrap_or(0);
    log::debug!(
        "[bake] {} -> {bytes} B (tier={} estaticas={} play={} skinned={} clips={})",
        raiasset_path.display(),
        if input.bake_tier == 0 {
            "completa".to_string()
        } else {
            format!("{}px", input.bake_tier)
        },
        input.editor_parts.len(),
        input.play_parts.as_ref().map_or(0, Vec::len),
        input.skinned_parts.as_ref().map_or(0, Vec::len),
        input.clips.len()
    );
    Ok(())
}

pub fn current_importer_version() -> u16 {
    RAI_IMPORTER_VERSION
}
