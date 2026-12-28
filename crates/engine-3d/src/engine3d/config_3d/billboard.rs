//! GPU side of the vegetation billboards. The albedo and normal atlases go to
//! the standard texture array, whose side follows the texture tier; both CPU
//! sizes are kept to upload them again when that side changes.

use std::sync::Arc;

use crate::engine3d::config_3d::mesh_impostor::{IMPOSTOR_SIDE, Impostor};
use crate::engine3d::engine::State;
use crate::engine3d::texture::{MaterialTextureKind, MaterialTextureRole};

struct Atlas {
    tex_idx: usize,
    full: Arc<[u8]>,
    half: Arc<[u8]>,
}

impl Atlas {
    /// Pixels and side that fit a texture array of `array_side`.
    fn level(full: &Arc<[u8]>, half: &Arc<[u8]>, array_side: u32) -> (Arc<[u8]>, u32) {
        let side = IMPOSTOR_SIDE as u32;
        if array_side < side {
            (Arc::clone(half), side / 2)
        } else {
            (Arc::clone(full), side)
        }
    }
}

pub struct Billboard {
    pub albedo_tex: usize,
    atlases: [Atlas; 2],
}

impl State {
    pub(crate) fn upload_billboard(
        &mut self,
        impostor: &Impostor,
        texture_key: &str,
    ) -> Option<Billboard> {
        let albedo = self.upload_billboard_atlas(
            &format!("{texture_key}::billboard"),
            [&impostor.rgba, &impostor.half[0]],
            MaterialTextureKind::Color,
        )?;
        let normal = self.upload_billboard_atlas(
            &format!("{texture_key}::billboard-normal"),
            [&impostor.normals, &impostor.half[1]],
            MaterialTextureKind::Normal,
        )?;
        Some(Billboard {
            albedo_tex: albedo.tex_idx,
            atlases: [albedo, normal],
        })
    }

    fn upload_billboard_atlas(
        &mut self,
        key: &str,
        [full, half]: [&Arc<[u8]>; 2],
        kind: MaterialTextureKind,
    ) -> Option<Atlas> {
        let (rgba, side) = Atlas::level(full, half, self.texture_array.side());
        // A model loaded again keeps the layer it already had.
        let layer = match self.texture_path_layers.get(key).copied() {
            Some(layer) => {
                self.reupload_billboard_layer(layer, &rgba, side);
                layer
            }
            None => self.pack_texture_layer_kind(
                Some(key),
                &rgba,
                side,
                side,
                kind,
                MaterialTextureRole::Map,
            ),
        };
        if layer == self.fallback_layer {
            log::warn!("[billboard] no se pudo subir {key}");
            return None;
        }
        Some(Atlas {
            tex_idx: self.ensure_tex_idx_for_layer(layer),
            full: Arc::clone(full),
            half: Arc::clone(half),
        })
    }

    fn reupload_billboard_layer(&mut self, layer: u32, rgba: &[u8], side: u32) {
        let gpu = self.vulkan.clone();
        if let Err(error) = self
            .texture_array
            .reupload_layer(&gpu, layer, rgba, side, side)
        {
            log::error!("[billboard] no se pudo re-subir la capa {layer}: {error}");
        }
    }

    /// Normal atlas of the billboard whose albedo is `albedo_tex`.
    pub(crate) fn billboard_normal_tex(&self, albedo_tex: usize) -> Option<usize> {
        self.billboards
            .values()
            .find(|billboard| billboard.albedo_tex == albedo_tex)
            .map(|billboard| billboard.atlases[1].tex_idx)
    }

    pub(crate) fn queue_billboard_reuploads(&mut self) {
        self.billboard_reuploads = self.billboards.keys().copied().collect();
    }

    /// One model per frame, so a tier change does not stall a frame.
    pub(crate) fn poll_billboard_reuploads(&mut self) {
        let Some(mesh_idx) = self.billboard_reuploads.pop() else {
            return;
        };
        let Some(billboard) = self.billboards.get(&mesh_idx) else {
            return;
        };
        let array_side = self.texture_array.side();
        let pending = billboard.atlases.each_ref().map(|atlas| {
            (
                atlas.tex_idx,
                Atlas::level(&atlas.full, &atlas.half, array_side),
            )
        });
        let started = std::time::Instant::now();
        for (tex_idx, (rgba, side)) in pending {
            let layer = self.texture_layer_for(tex_idx);
            self.reupload_billboard_layer(layer, &rgba, side);
        }
        log::debug!(
            "[billboard] re-subido en {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}
