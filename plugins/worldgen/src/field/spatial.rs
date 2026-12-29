//! Índice espacial XZ para sitios de features.
//!
//! Usa buckets de rejilla: cada elemento se inserta en **todas** las celdas que
//! solapa su AABB expandido por su radio máximo, de modo que la consulta solo
//! necesita la celda del punto consultado (O(1) por punto).

use std::collections::HashMap;

use glam::Vec2;

use crate::planner::Site;

/// Tamaño de celda para sitios de features (metros).
const SITE_CELL: i32 = 16;
/// Margen (metros) del AABB de un sitio: la orilla (lodo + suelo) se lee un
/// poco más allá del vaso; sin él se corta en el borde de la celda.
const SITE_QUERY_PAD: f32 = 6.0;
/// Índice espacial de sitios de features (montañas, colinas, llanuras, lagos).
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
