//! Planificador de features (F3/F4): convierte la config en una lista concreta y
//! determinista de sitios, cuevas y ríos que respetan **cuotas máximas**,
//! tamaños y separaciones.
//!
//! El plan es una función pura de `(seed, config)` y de la heightfield base
//! (para ríos descendentes y niveles de agua), por lo que es reproducible y
//! serializable para persistencia (F8).

mod caves;
mod caves_v2;
mod placement;
mod rivers;
mod rivers_v2;

use glam::{Vec2, Vec3};

pub use caves_v2::{
    CAVE_GRADE, CAVE_HEIGHT_RATIO, CavePool, CaveSpike, CaveWalk, POOL_DEPTH, POOL_FREEBOARD,
    SPIKE_BASE, SPIKE_TIP,
};

use crate::config::WorldGenConfig;
use crate::field::HeightField;
use crate::scale::{fit_config_to_world, generation_density, lake_radius, river_size};
use crate::seed::{Rng, SALT_CAVES, SALT_PLANNER, SALT_RIVERS, domain_seed};

/// Cuánto más ancha es la base de una montaña desde la versión 2.
const MASSIF_SPREAD: f32 = 1.55;
/// Y cuánto de su altura conserva: ancha y alta a la vez sería una pared.
pub(crate) const MASSIF_HEIGHT: f32 = 0.72;

/// Clases de feature localizable con sitio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureKind {
    /// Montaña (máscara irregular; mesetas + crestas).
    Mountain,
    /// Colina (amplitud FBM local).
    Hill,
    /// Valle (depresión suave).
    Valley,
    /// Llanura (aplanamiento del microdetalle).
    Plain,
    /// Acantilado (terrazas).
    Cliff,
    /// Lago (cuenca con nivel de agua plano).
    Lake,
}

/// Sitio concreto de un feature en el mundo.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    /// Clase del feature.
    pub kind: FeatureKind,
    /// Centro XZ del sitio (metros).
    pub pos: Vec2,
    /// Radio de influencia (metros).
    pub radius: f32,
    /// Valor principal: altura (montaña/colina), profundidad (valle/lago) o
    /// salto de terraza (acantilado).
    pub value: f32,
    /// Perfil de montaña: `0` = meseta, `1` = cresta afilada. Otros sitios 0.5.
    pub ridge: f32,
}

impl Site {
    /// Alcance XZ del sitio con elipse y costa irregular (AABB / índice).
    #[inline]
    #[must_use]
    pub fn footprint_reach(&self) -> f32 {
        self.radius * 1.55
    }

    /// Distancia normalizada al borde (`1` = orilla). Elipse + armónicos: no
    /// es un círculo. La máscara de ruido deforma el cupo del planificador.
    #[must_use]
    pub fn norm_dist(&self, x: f32, z: f32) -> f32 {
        let shape = self.footprint(x, z, 1.0);
        let radius = self.radius * shape.shore.clamp(0.55, 1.55);
        if radius <= 1.0e-4 {
            return f32::INFINITY;
        }
        shape.distance / radius
    }

    /// Como [`Self::norm_dist`] para las montañas anchas: huella casi redonda,
    /// cuya costa irregular se apaga hacia la cima para no dibujar aristas que
    /// se junten en el centro.
    #[must_use]
    pub(crate) fn dome_dist(&self, x: f32, z: f32) -> f32 {
        let shape = self.footprint(x, z, 0.3);
        if self.radius <= 1.0e-4 {
            return f32::INFINITY;
        }
        let round = shape.distance / self.radius;
        let shore = 1.0 + (shape.shore - 1.0) * 0.35 * crate::field::smoothstep(0.0, 0.7, round);
        round / shore.clamp(0.7, 1.45)
    }

    /// `stretch` reduce el aplastamiento de la elipse (`1` = el completo).
    fn footprint(&self, x: f32, z: f32, stretch: f32) -> Footprint {
        let dx = x - self.pos.x;
        let dz = z - self.pos.y;
        let mut rng = footprint_rng(self);
        let yaw = rng.range_f32(0.0, std::f32::consts::TAU);
        let (s, c) = yaw.sin_cos();
        let aspect = 1.0 - (1.0 - rng.range_f32(0.52, 0.82)) * stretch;
        let rx = dx * c + dz * s;
        let rz = -dx * s + dz * c;
        let lx = rx;
        let lz = rz / aspect;
        let ang = lz.atan2(lx);
        let a1 = rng.range_f32(0.16, 0.34);
        let p1 = rng.range_f32(0.0, std::f32::consts::TAU);
        let a2 = rng.range_f32(0.08, 0.20);
        let p2 = rng.range_f32(0.0, std::f32::consts::TAU);
        let a3 = rng.range_f32(0.04, 0.12);
        let p3 = rng.range_f32(0.0, std::f32::consts::TAU);
        let shore = 1.0
            + a1 * (2.0 * ang + p1).sin()
            + a2 * (3.0 * ang + p2).sin()
            + a3 * (5.0 * ang + p3).sin();
        Footprint {
            distance: lx.hypot(lz),
            shore,
        }
    }
}

/// Posición de un punto respecto a la huella de un sitio.
struct Footprint {
    /// Distancia al centro en la elipse girada (metros).
    distance: f32,
    /// Factor de la costa irregular en esa dirección.
    shore: f32,
}

fn footprint_rng(site: &Site) -> Rng {
    Rng::from_u64(
        (site.pos.x.to_bits() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (site.pos.y.to_bits() as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ (site.radius.to_bits() as u64),
    )
}

/// Segmento de túnel de cueva (cápsula 3D `a → b`).
#[derive(Debug, Clone, Copy)]
pub struct TunnelSegment {
    /// Extremo inicial (metros).
    pub a: Vec3,
    /// Extremo final (metros).
    pub b: Vec3,
    /// Radio del túnel (metros).
    pub radius: f32,
    /// `true` en el tramo de entrada (boca en superficie, sección elíptica).
    pub entrance: bool,
}

/// Sala subterránea (esfera).
#[derive(Debug, Clone, Copy)]
pub struct CaveRoom {
    /// Centro (metros).
    pub center: Vec3,
    /// Radio (metros).
    pub radius: f32,
}

/// Sistema de cuevas: un túnel con entrada en superficie + rooms.
#[derive(Debug, Clone, Default)]
pub struct CaveSystem {
    /// Túneles del sistema.
    pub segments: Vec<TunnelSegment>,
    /// Salas del sistema.
    pub rooms: Vec<CaveRoom>,
    /// Profundidad objetivo bajo la superficie (metros).
    pub target_depth: f32,
    /// Walkable layout, from terrain version 2.
    pub walk: Option<CaveWalk>,
}

/// Río: polilínea descendente con cauce y cascadas detectadas.
#[derive(Debug, Clone, Default)]
pub struct RiverPath {
    /// Puntos de la polilínea (x, z) con su altura de superficie.
    pub points: Vec<(Vec2, f32)>,
    /// Semiancho del cauce (metros).
    pub width: f32,
    /// Profundidad del cauce (metros).
    pub depth: f32,
    /// Posiciones de cascada detectadas (salto > umbral).
    pub waterfalls: Vec<Vec2>,
}

/// Si algún río desemboca en el lago `site`.
fn ends_in(rivers: &[RiverPath], site: &Site) -> bool {
    rivers.iter().any(|river| {
        river
            .points
            .last()
            .is_some_and(|(p, _)| site.norm_dist(p.x, p.y) < 1.0)
    })
}

impl RiverPath {
    /// Distancia en planta al eje del cauce.
    pub(crate) fn distance(&self, p: Vec2) -> f32 {
        self.points.windows(2).fold(f32::MAX, |least, pair| {
            let (a, ab) = (pair[0].0, pair[1].0 - pair[0].0);
            let t = ((p - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            least.min(p.distance(a + ab * t))
        })
    }
}

/// Lago con su nivel de agua (datos para las mallas de agua de F6).
#[derive(Debug, Clone, Copy)]
pub struct LakeInfo {
    /// Centro XZ.
    pub pos: Vec2,
    /// Radio de la cuenca (metros).
    pub radius: f32,
    /// Altura Y de la superficie del agua.
    pub water_level: f32,
    /// Profundidad máxima del vaso (metros).
    pub depth: f32,
}

/// Plan completo del mundo. Determinista dado `(seed, config)` y la heightfield
/// base; se genera una vez en `DensityField::new`.
#[derive(Debug, Clone, Default)]
pub struct FeaturePlan {
    /// Sitios de features de terreno.
    pub sites: Vec<Site>,
    /// Sistemas de cuevas.
    pub caves: Vec<CaveSystem>,
    /// Ríos.
    pub rivers: Vec<RiverPath>,
    /// Lagos con nivel de agua.
    pub lakes: Vec<LakeInfo>,
    /// Cascadas detectadas (de ríos).
    pub waterfalls: Vec<Vec2>,
}

/// Margen mínimo (m) entre el borde de un lago y el pie de una montaña.
const LAKE_MOUNTAIN_GAP: f32 = 22.0;

impl FeaturePlan {
    /// Genera el plan completo de forma determinista.
    #[must_use]
    pub fn generate(config: &WorldGenConfig, base: &HeightField) -> Self {
        let mut fitted = config.clone();
        fit_config_to_world(&mut fitted);
        let config = &fitted;
        let mut rng = Rng::new(domain_seed(config.seed, SALT_PLANNER));
        let extent = Vec2::new(config.bounds.width, config.bounds.length);
        let grade = base.land_grade();
        let density = generation_density(&config.bounds);
        let mut plan = Self::default();

        // Versión 2: una sola cordillera de macizos anchos en la zona alta.
        let massifs = config.terrain.version >= 2;
        let (spread, height) = if massifs {
            (MASSIF_SPREAD, MASSIF_HEIGHT)
        } else {
            (1.0, 1.0)
        };
        let mountain = |rng: &mut Rng, r: f32, pos: Vec2| Site {
            kind: FeatureKind::Mountain,
            pos,
            radius: r * spread,
            value: config.mountains.max_height * rng.range_f32(0.78, 1.0) * height,
            ridge: rng.range_f32(0.88, 1.0),
        };
        let mountains = if massifs {
            // La cordillera deja libre el paso del río.
            let frame = rivers_v2::Frame::new(grade);
            let pass =
                rivers_v2::pass_lane(config, &frame).map(|lane| (lane, river_size(config).0));
            placement::place_range(&config.mountains.base, &mut rng, &frame, pass, mountain)
        } else {
            placement::place_spread_sites(
                &config.mountains.base,
                density,
                &mut rng,
                mountain,
                |rng, index, sectors| {
                    placement::rng_pos_along_half(rng, extent, grade, true, index, sectors)
                },
            )
        };
        plan.sites.extend(mountains);

        let hills = placement::place_sites(
            &config.hills.base,
            density,
            &mut rng,
            &plan.sites,
            // Las colinas evitan solapar montañas (por distancia).
            |site, _, d| site.kind != FeatureKind::Mountain || d >= site.radius,
            |rng, r| Site {
                kind: FeatureKind::Hill,
                pos: placement::rng_pos(rng, extent),
                radius: r,
                value: config.hills.max_height * rng.range_f32(0.5, 1.0),
                ridge: 0.5,
            },
        );
        plan.sites.extend(hills);

        let valleys = placement::place_sites(
            &config.valleys.base,
            density,
            &mut rng,
            &plan.sites,
            |_, _, _| true,
            |rng, r| Site {
                kind: FeatureKind::Valley,
                pos: placement::rng_pos(rng, extent),
                radius: r,
                value: config.valleys.max_depth * rng.range_f32(0.6, 1.0),
                ridge: 0.5,
            },
        );
        plan.sites.extend(valleys);

        let plains = placement::place_sites(
            &config.plains.base,
            density,
            &mut rng,
            &plan.sites,
            |_, _, _| true,
            |rng, r| Site {
                kind: FeatureKind::Plain,
                pos: placement::rng_pos(rng, extent),
                radius: r,
                value: config.plains.max_roughness,
                ridge: 0.5,
            },
        );
        plan.sites.extend(plains);

        let cliffs = placement::place_sites(
            &config.cliffs.base,
            density,
            &mut rng,
            &plan.sites,
            |_, _, _| true,
            |rng, r| Site {
                kind: FeatureKind::Cliff,
                pos: placement::rng_pos(rng, extent),
                radius: r,
                value: config.cliffs.drop_height,
                ridge: 0.5,
            },
        );
        plan.sites.extend(cliffs);

        // Orden canónico de los sitios terrestres ANTES de usarlos: la suma de
        // contribuciones de sitios solapados depende del orden en float, y el
        // plan, la función de altura del planner y el terreno final del campo
        // deben coincidir bit a bit.
        plan.sites.sort_by(|a, b| {
            a.pos
                .x
                .total_cmp(&b.pos.x)
                .then(a.pos.y.total_cmp(&b.pos.y))
        });

        // A partir de aquí, TODO lo que se ancla a la superficie usa la altura
        // **con plan** (sitios ya colocados): si un valle rebaja el terreno,
        // bocas de cueva, cauces y niveles de agua quedan pegados a él.
        let height_base = base.with_ceiling(config.bounds.height);
        let terrain_height = crate::field::plan_height_fn(plan.sites.clone(), &height_base);

        // Lagos DESPUÉS de fijar la función de altura: su nivel de agua se
        // calcula con la superficie **sin el propio vaso** (el lago llena la
        // cuenca hasta el nivel del terreno original). Se añaden al final del
        // canonical order (sin re-sort) para no alterar la suma en float.
        let lake_sectors = placement::budget_sites(config.lakes.base.max_count, density).max(1);
        let mut lake_slot = 0u32;
        let lake_sites = placement::place_sites(
            &config.lakes.base,
            density,
            &mut rng,
            &plan.sites,
            // Los lagos evitan montañas y colinas (cuencas en terreno bajo/medio).
            // Con la montaña cuenta el borde del vaso, no solo su centro: si no,
            // la cuenca se come la ladera.
            |site, candidate, d| match site.kind {
                FeatureKind::Mountain => d >= site.radius + candidate.radius + LAKE_MOUNTAIN_GAP,
                FeatureKind::Hill => d >= site.radius,
                _ => true,
            },
            |rng, r| {
                let pos = placement::rng_pos_along_half(
                    rng,
                    extent,
                    grade,
                    false,
                    lake_slot,
                    lake_sectors,
                );
                lake_slot = lake_slot.wrapping_add(1);
                Site {
                    kind: FeatureKind::Lake,
                    pos,
                    radius: r,
                    value: config.lakes.max_depth * rng.range_f32(0.78, 1.0),
                    ridge: 0.5,
                }
            },
        );
        let mut lake_sites = lake_sites;
        if massifs {
            for site in &mut lake_sites {
                site.radius = lake_radius(config, site.radius);
            }
        }
        for site in &lake_sites {
            let shore = terrain_height(site.pos.x, site.pos.y);
            // El vaso no puede bajar del piso, así que el agua tampoco: si no,
            // el nivel queda bajo el terreno recortado.
            let water_level = (shore - 0.5).max(crate::config::TERRAIN_FLOOR);
            plan.lakes.push(LakeInfo {
                pos: site.pos,
                radius: site.radius,
                water_level,
                depth: site.value,
            });
        }
        plan.sites.extend(lake_sites);

        // Ríos: nacen en montañas o en el borde del disco y bajan.
        if massifs {
            plan.rivers = rivers_v2::plan_rivers(
                config,
                &terrain_height,
                &mut plan.lakes,
                &mut plan.sites,
                grade,
            );
            // Los lagos sin río que tocarían a uno agrandado se descartan.
            let fed: Vec<Site> = plan
                .sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Lake && ends_in(&plan.rivers, site))
                .copied()
                .collect();
            let rivers = &plan.rivers;
            let merged: Vec<Vec2> = plan
                .sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Lake && !ends_in(rivers, site))
                .filter(|site| {
                    fed.iter()
                        .any(|lake| lake.pos.distance(site.pos) < (lake.radius + site.radius) * 1.3)
                })
                .map(|site| site.pos)
                .collect();
            plan.sites
                .retain(|site| site.kind != FeatureKind::Lake || !merged.contains(&site.pos));
            plan.lakes.retain(|lake| !merged.contains(&lake.pos));
            // Una hondonada bajo un cauce obligaría a excavar todo lo que sube
            // después: se descarta.
            let rivers = &plan.rivers;
            // Un lago que un río cruza sin desembocar en él se vaciaría por
            // el cauce.
            let crossed: Vec<Vec2> = plan
                .sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Lake)
                .filter(|site| {
                    !ends_in(rivers, site)
                        && rivers.iter().any(|river| {
                            river.distance(site.pos) < site.footprint_reach() + river.width * 1.5
                        })
                })
                .map(|site| site.pos)
                .collect();
            plan.sites
                .retain(|site| site.kind != FeatureKind::Lake || !crossed.contains(&site.pos));
            plan.lakes.retain(|lake| !crossed.contains(&lake.pos));
            // Tampoco queda una boca de cueva sobre un cauce.
            plan.caves.retain(|system| {
                system.segments.iter().filter(|s| s.entrance).all(|s| {
                    rivers.iter().all(|river| {
                        let clear = s.radius + river.width * 1.5;
                        [s.a, s.b]
                            .iter()
                            .all(|p| river.distance(Vec2::new(p.x, p.z)) > clear)
                    })
                })
            });
            plan.sites.retain(|site| {
                site.kind != FeatureKind::Valley
                    || rivers
                        .iter()
                        .flat_map(|river| &river.points)
                        .all(|(p, _)| p.distance(site.pos) > site.radius + 8.0)
            });
        } else if config.rivers.enabled {
            let mut river_rng = Rng::new(domain_seed(config.seed, SALT_RIVERS));
            let max_rivers = placement::budget_sites(config.rivers.max_count, density);
            let attempts = max_rivers.saturating_mul(16).max(16);
            for _ in 0..attempts {
                if plan.rivers.len() as u32 >= max_rivers {
                    break;
                }
                let river = rivers::walk_river(
                    config,
                    &terrain_height,
                    &mut river_rng,
                    &plan.lakes,
                    &plan.sites,
                    grade,
                );
                if river.points.len() >= 8 {
                    plan.waterfalls.extend(river.waterfalls.iter().copied());
                    plan.rivers.push(river);
                }
            }
        }

        // Cuevas: túneles-gusano con entrada en superficie (F4).
        // Desde la versión 2 las cuevas esperan al terreno terminado.
        if config.caves.enabled && config.terrain.version < 2 {
            let mut cave_rng = Rng::new(domain_seed(config.seed, SALT_CAVES));
            let max_caves = placement::budget_sites(config.caves.max_count, density);
            let attempts = max_caves.saturating_mul(8).max(8);
            for _ in 0..attempts {
                if plan.caves.len() as u32 >= max_caves {
                    break;
                }
                let Some(system) = caves::walk_cave(
                    config,
                    &terrain_height,
                    &mut cave_rng,
                    &plan.lakes,
                    &plan.sites,
                    &plan.caves,
                    &plan.rivers,
                    grade,
                ) else {
                    continue;
                };
                plan.caves.push(system);
            }
        }

        plan
    }

    /// Cuevas transitables de la versión 2, sobre el terreno ya terminado.
    pub(crate) fn dig_walkable_caves(
        &mut self,
        config: &WorldGenConfig,
        height_at: &dyn Fn(f32, f32) -> f32,
        grade: crate::field::LandGrade,
    ) {
        if config.caves.enabled {
            caves_v2::generate(config, height_at, self, grade);
        }
    }

    /// Cota Y más baja de túneles y salas (centro menos radio). `+∞` si no hay cuevas.
    #[must_use]
    pub fn lowest_carve_y(&self) -> f32 {
        let mut lowest = f32::MAX;
        for system in &self.caves {
            for segment in &system.segments {
                lowest = lowest
                    .min(segment.a.y - segment.radius)
                    .min(segment.b.y - segment.radius);
            }
            for room in &system.rooms {
                lowest = lowest.min(room.center.y - room.radius);
            }
        }
        lowest
    }
}
