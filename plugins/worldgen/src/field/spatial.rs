//! Índices espaciales XZ para sitios de features y roca añadida.
//!
//! Ambos usan buckets de rejilla: cada elemento se inserta en **todas** las
//! celdas que solapa su AABB expandido por su radio máximo, de modo que la
//! consulta solo necesita la celda del punto consultado (O(1) por punto).

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use crate::field::Terrain;
use crate::planner::{FeatureKind, FeaturePlan, Site};

/// Tamaño de celda para sitios de features (metros).
const SITE_CELL: i32 = 16;
/// Margen (metros) del AABB de un sitio: la orilla (lodo + suelo) se lee un
/// poco más allá del vaso; sin él se corta en el borde de la celda.
const SITE_QUERY_PAD: f32 = 6.0;
/// Tamaño de celda para shapes de carving (metros).
const CARVE_CELL: i32 = 8;
/// Índice espacial de sitios de features (montañas, colinas, valles, llanuras,
/// acantilados, lagos).
#[derive(Debug, Default)]
pub(crate) struct SiteIndex {
    sites: Vec<Site>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
}

impl SiteIndex {
    /// Construye el índice a partir de los sitios del plan.
    #[must_use]
    pub fn new(sites: Vec<Site>) -> Self {
        let mut index = Self {
            sites,
            buckets: HashMap::new(),
        };
        for (i, site) in index.sites.iter().enumerate() {
            insert_aabb(
                &mut index.buckets,
                site.pos,
                site.footprint_reach().max(1.0) + SITE_QUERY_PAD,
                i as u32,
                SITE_CELL,
            );
        }
        index
    }

    /// Sitios cuyas celdas contienen el punto XZ (candidatos con solape real).
    #[inline]
    pub fn query(&self, x: f32, z: f32) -> impl Iterator<Item = &Site> {
        let key = (
            x.div_euclid(SITE_CELL as f32) as i32,
            z.div_euclid(SITE_CELL as f32) as i32,
        );
        self.buckets
            .get(&key)
            .into_iter()
            .flatten()
            .map(move |&i| &self.sites[i as usize])
    }
}

/// Formación rocosa: bulto aditivo (overhangs de acantilados).
#[derive(Debug, Clone, Copy)]
struct Rock {
    center: Vec3,
    radius: f32,
    strength: f32,
}

/// Índice espacial de la roca añadida.
#[derive(Debug)]
pub(crate) struct CarveIndex {
    rocks: Vec<Rock>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
}

impl CarveIndex {
    /// Construye el índice a partir del plan. La altura de anclaje usa el
    /// terreno **con plan**, así la roca queda pegada a la superficie real.
    ///
    /// Lagos y cauces ya están en la altura del terreno y las cuevas tienen su
    /// propio volumen (`field/caves.rs`).
    #[must_use]
    pub fn from_plan(plan: &FeaturePlan, terrain: &Terrain) -> Self {
        let height_at = |x: f32, z: f32| terrain.height_at(x, z);
        let mut rocks = Vec::new();
        for site in plan.sites.iter().filter(|s| s.kind == FeatureKind::Cliff) {
            push_rock_formation(&mut rocks, site, &height_at);
        }
        // Ninguna roca se planta en un río.
        rocks.retain(|rock: &Rock| {
            let at = Vec2::new(rock.center.x, rock.center.z);
            plan.rivers
                .iter()
                .all(|river| river.distance(at) > rock.radius + river.width * 1.5)
        });
        let mut buckets = HashMap::new();
        for (i, rock) in rocks.iter().enumerate() {
            insert_aabb(
                &mut buckets,
                Vec2::new(rock.center.x, rock.center.z),
                rock.radius.max(1.0),
                i as u32,
                CARVE_CELL,
            );
        }
        Self { rocks, buckets }
    }

    /// Cajas de las formas que pueden dejar terreno suelto.
    pub(crate) fn solid_boxes(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.rocks.iter().map(|rock| {
            (
                rock.center - Vec3::splat(rock.radius),
                rock.center + Vec3::splat(rock.radius),
            )
        })
    }

    /// Carve aditivo (formaciones rocosas): **suma** determinista en orden de
    /// inserción; los overhangs cuelgan de los acantilados.
    pub fn add_at(&self, x: f32, y: f32, z: f32) -> f32 {
        let key = (
            x.div_euclid(CARVE_CELL as f32) as i32,
            z.div_euclid(CARVE_CELL as f32) as i32,
        );
        let Some(indices) = self.buckets.get(&key) else {
            return 0.0;
        };
        let p = Vec3::new(x, y, z);
        let mut add = 0.0f32;
        for &i in indices {
            let rock = &self.rocks[i as usize];
            let d = p.distance(rock.center);
            if d < rock.radius {
                let t = 1.0 - d / rock.radius;
                add += rock.strength * t * t;
            }
        }
        add
    }
}

/// Formaciones rocosas aditivas ancladas a la superficie local del acantilado.
fn push_rock_formation(rocks: &mut Vec<Rock>, site: &Site, height_at: &dyn Fn(f32, f32) -> f32) {
    let mut rng = crate::seed::Rng::from_u64(
        (site.pos.x.to_bits() as u64) << 32 | site.pos.y.to_bits() as u64,
    );
    let count = 3 + (rng.next_f32() * 3.0) as u32;
    for _ in 0..count {
        let angle = rng.range_f32(0.0, std::f32::consts::TAU);
        let dist = site.radius * rng.range_f32(0.3, 0.7);
        let x = site.pos.x + angle.cos() * dist;
        let z = site.pos.y + angle.sin() * dist;
        // Anclado a la superficie local (con plan), sobresaliendo 1–3 m.
        let y = height_at(x, z) + rng.range_f32(1.0, 3.0);
        rocks.push(Rock {
            center: Vec3::new(x, y, z),
            radius: rng.range_f32(2.0, 5.0),
            strength: site.value * 0.5,
        });
    }
}

/// Inserta un disco XZ de radio `reach` en las celdas que solapa su AABB.
fn insert_aabb(
    buckets: &mut HashMap<(i32, i32), Vec<u32>>,
    pos: Vec2,
    reach: f32,
    index: u32,
    cell: i32,
) {
    let cell_f = cell as f32;
    let min_x = ((pos.x - reach) / cell_f).floor() as i32;
    let max_x = ((pos.x + reach) / cell_f).floor() as i32;
    let min_z = ((pos.y - reach) / cell_f).floor() as i32;
    let max_z = ((pos.y + reach) / cell_f).floor() as i32;
    for cx in min_x..=max_x {
        for cz in min_z..=max_z {
            buckets.entry((cx, cz)).or_default().push(index);
        }
    }
}
