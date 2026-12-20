use glam::Vec3;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

use super::{SMALL, poly6};

// ---------------------------------------------------------------------------
// Hash espacial 3D + ordenación por celda
// ---------------------------------------------------------------------------

/// B4 — hasher de búsqueda con semilla fija. El `DefaultHasher` de `std` se
/// siembra al azar por proceso, así que el orden de vecinos cambiaba entre
/// ejecuciones y con él el resultado en coma flotante.
struct FnvHasher(u64);

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= *byte as u64;
            self.0 = self.0.wrapping_mul(0x1000_0000_01b3);
        }
    }
}

#[derive(Default)]
struct FnvBuildHasher;

impl BuildHasher for FnvBuildHasher {
    type Hasher = FnvHasher;

    fn build_hasher(&self) -> Self::Hasher {
        FnvHasher(0xcbf2_9ce4_8422_2325 ^ 1820)
    }
}

/// Grid de celdas de tamaño h: celda → índices de partículas. Se reconstruye por
/// substep y la lista de vecinos se cachea a partir de él (las iteraciones del
/// solver reutilizan la cache con chequeo de distancia, como en el shader GPU).
pub(super) struct SpatialGrid {
    cell_size: f32,
    cells: HashMap<(i32, i32, i32), Vec<u32>, FnvBuildHasher>,
}

/// B4 — datos del vecino calculados una vez al construir la lista y
/// reutilizados por todas las fases que lean posiciones reales. `dir` es la
/// dirección normalizada desde la partícula hacia el vecino (i − j).
#[derive(Clone, Copy)]
pub(super) struct Neighbor {
    pub(super) index: u32,
    pub(super) dir: [f32; 3],
    pub(super) rlen: f32,
    pub(super) w: f32,
}

impl SpatialGrid {
    pub(super) fn build(positions: &[[f32; 3]], cell_size: f32) -> Self {
        let mut cells: HashMap<(i32, i32, i32), Vec<u32>, FnvBuildHasher> = HashMap::default();
        for (i, p) in positions.iter().enumerate() {
            let key = (
                (p[0] / cell_size).floor() as i32,
                (p[1] / cell_size).floor() as i32,
                (p[2] / cell_size).floor() as i32,
            );
            cells.entry(key).or_default().push(i as u32);
        }
        Self { cell_size, cells }
    }

    /// Vecinos dentro de h de `p` (busca las 27 celdas alrededor). `source` es
    /// el slice con el que se construyó el grid (el índice devuelto indexa en
    /// él); `skip` es un índice de `source` a excluir (la propia partícula,
    /// `usize::MAX` cuando se consulta la nube de frontera). Caché con tope:
    /// el shader usa `MAX_NEIGHBORS_PER_PARTICLE = 64`; aquí 48 basta en CPU.
    pub(super) fn neighbors(
        &self,
        source: &[[f32; 3]],
        skip: usize,
        p: [f32; 3],
        h: f32,
        cap: usize,
    ) -> Vec<u32> {
        let base = (
            (p[0] / self.cell_size).floor() as i32,
            (p[1] / self.cell_size).floor() as i32,
            (p[2] / self.cell_size).floor() as i32,
        );
        let h2 = h * h;
        let mut out = Vec::new();
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let Some(cell) = self.cells.get(&(base.0 + dx, base.1 + dy, base.2 + dz))
                    else {
                        continue;
                    };
                    for &j in cell {
                        let j = j as usize;
                        if j == skip || out.len() >= cap {
                            continue;
                        }
                        let d = sub(source[j], p);
                        if dot(d, d) < h2 {
                            out.push(j as u32);
                        }
                    }
                }
            }
        }
        out
    }

    /// Igual que `neighbors`, pero guarda también distancia, dirección y peso
    /// del kernel. Convierte cada búsqueda en un único `sqrt`/`pow`.
    pub(super) fn neighbors_detailed(
        &self,
        source: &[[f32; 3]],
        skip: usize,
        p: [f32; 3],
        h: f32,
        cap: usize,
    ) -> Vec<Neighbor> {
        let base = (
            (p[0] / self.cell_size).floor() as i32,
            (p[1] / self.cell_size).floor() as i32,
            (p[2] / self.cell_size).floor() as i32,
        );
        let h2 = h * h;
        let mut out: Vec<Neighbor> = Vec::new();
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let Some(cell) = self.cells.get(&(base.0 + dx, base.1 + dy, base.2 + dz))
                    else {
                        continue;
                    };
                    for &j in cell {
                        let j = j as usize;
                        if j == skip || out.len() >= cap {
                            continue;
                        }
                        let r = sub(p, source[j]);
                        let r2 = dot(r, r);
                        if r2 >= h2 || r2 <= SMALL {
                            continue;
                        }
                        let rlen = r2.sqrt();
                        let scale = 1.0 / rlen;
                        out.push(Neighbor {
                            index: j as u32,
                            dir: [r[0] * scale, r[1] * scale, r[2] * scale],
                            rlen,
                            w: poly6(r2, h),
                        });
                    }
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Utilidades vec3 sobre [f32; 3]: delegan en glam, convertir solo en la frontera
// ---------------------------------------------------------------------------

pub(super) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    (Vec3::from(a) - Vec3::from(b)).to_array()
}

pub(super) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from(a).dot(Vec3::from(b))
}

pub(super) fn length(a: [f32; 3]) -> f32 {
    Vec3::from(a).length()
}

pub(super) fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    (Vec3::from(a) * s).to_array()
}

pub(super) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    (Vec3::from(a) + Vec3::from(b)).to_array()
}

pub(super) fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = length(a).max(SMALL);
    scale(a, 1.0 / len)
}
