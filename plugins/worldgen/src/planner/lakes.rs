//! Colocación de lagos: siempre dentro del mundo visible, repartidos a lo
//! ancho de la zona baja para que los ríos puedan desembocar en ellos.

use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::scale::lake_radius;
use crate::seed::Rng;

use super::rivers::Frame;
use super::{FeatureKind, Site};

/// Separación entre un lago y el pie de una montaña, si cabe.
const MOUNTAIN_GAP: f32 = 22.0;
/// Distancia entre centros, en suma de radios: la huella llega a 1,35.
const APART: f32 = 1.35;
/// Margen al borde del mundo visible, en radios.
const EDGE_RADII: f32 = 1.1;
/// Candidatas por franja.
const CANDIDATES: u32 = 192;

/// `true` si `pos` deja hueco a los montes y a los lagos ya plantados.
fn spot_free(sites: &[Site], lakes: &[Site], pos: Vec2, radius: f32, gap: f32) -> bool {
    sites.iter().all(|site| {
        site.kind != FeatureKind::Mountain || site.pos.distance(pos) >= site.radius + radius + gap
    }) && lakes
        .iter()
        .all(|lake| lake.pos.distance(pos) >= (lake.radius + radius) * APART)
}

/// Sondeo de un lago: radio, margen al borde y calle preferida.
struct LakeSearch<'a> {
    frame: &'a Frame,
    sites: &'a [Site],
    lakes: &'a [Site],
    radius: f32,
    edge: f32,
    lane: f32,
}

impl LakeSearch<'_> {
    fn band(&self, rng: &mut Rng, top: f32, gap: f32) -> Option<Vec2> {
        let (deep, wide) = (self.frame.deep, self.frame.wide);
        let top = top.clamp(self.edge, (deep - self.edge).max(self.edge));
        let mut best: Option<(f32, Vec2)> = None;
        for _ in 0..CANDIDATES {
            let u = rng.range_f32(self.edge, top);
            let v = rng.range_f32(self.edge, (wide - self.edge).max(self.edge));
            let pos = self.frame.world(u, v);
            if spot_free(self.sites, self.lakes, pos, self.radius, gap) {
                let off = (v - self.lane).abs();
                if best.is_none_or(|(least, _)| off < least) {
                    best = Some((off, pos));
                }
            }
        }
        best.map(|(_, pos)| pos)
    }

    /// Barrido en rejilla: con bases muy anchas quedan huecos pequeños que el
    /// muestreo al azar puede saltarse.
    fn grid(&self, top: f32) -> Option<Vec2> {
        let (deep, wide) = (self.frame.deep, self.frame.wide);
        let top = top.clamp(self.edge, (deep - self.edge).max(self.edge));
        let (span_u, span_v) = (
            (top - self.edge).max(0.0),
            (wide - 2.0 * self.edge).max(0.0),
        );
        let steps = (deep.max(wide) / (self.radius * 0.25).max(4.0))
            .ceil()
            .clamp(16.0, 96.0) as u32;
        let mut best: Option<(f32, Vec2)> = None;
        for iu in 0..=steps {
            for iv in 0..=steps {
                let u = self.edge + span_u * iu as f32 / steps as f32;
                let v = self.edge + span_v * iv as f32 / steps as f32;
                let pos = self.frame.world(u, v);
                if !spot_free(self.sites, self.lakes, pos, self.radius, 0.0) {
                    continue;
                }
                let score = u / deep.max(1.0) + 0.5 * (v - self.lane).abs() / wide.max(1.0);
                if best.is_none_or(|(least, _)| score < least) {
                    best = Some((score, pos));
                }
            }
        }
        best.map(|(_, pos)| pos)
    }
}

/// Los lagos pedidos que caben. Primero en la mitad baja; si no hay sitio, algo
/// más arriba y por último en cualquier punto del mundo visible.
pub(super) fn place_lakes(
    config: &WorldGenConfig,
    frame: &Frame,
    sites: &[Site],
    rng: &mut Rng,
) -> Vec<Site> {
    let mut lakes: Vec<Site> = Vec::new();
    let asked = &config.lakes.base;
    if !asked.enabled {
        return lakes;
    }
    let (deep, wide) = (frame.deep, frame.wide);
    for slot in 0..asked.max_count {
        let radius = lake_radius(config, rng.range_f32(asked.min_size, asked.max_size));
        let edge = radius * EDGE_RADII;
        if edge * 2.0 > deep.min(wide) {
            continue;
        }
        // Cada lago prefiere su calle.
        let lane = wide * (slot as f32 + rng.range_f32(0.2, 0.8)) / asked.max_count as f32;
        let low = deep * 0.5;
        let found = {
            let search = LakeSearch {
                frame,
                sites,
                lakes: &lakes,
                radius,
                edge,
                lane,
            };
            search
                .band(rng, low, MOUNTAIN_GAP)
                .or_else(|| search.band(rng, low, 0.0))
                .or_else(|| search.grid(low))
                .or_else(|| search.band(rng, deep * 0.65, MOUNTAIN_GAP))
                .or_else(|| search.band(rng, deep - edge, 0.0))
                .or_else(|| search.grid(deep - edge))
        };
        if let Some(pos) = found {
            lakes.push(Site {
                kind: FeatureKind::Lake,
                pos,
                radius,
                value: config.lakes.max_depth * rng.range_f32(0.78, 1.0),
                ridge: 0.5,
            });
        }
    }
    lakes
}
