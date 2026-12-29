//! Forma de cada montaña: huella, perfil, cimas y barrancos propios.
//!
//! Todo sale del sitio (posición, radio y variante), así que es determinista y
//! no se guarda en el plan. La huella alzada cabe siempre en el círculo de
//! radio `Site::radius`: ese radio es el que limita su anchura.

use std::cell::RefCell;

use glam::Vec2;

use crate::field::smoothstep;

use super::{Site, footprint_rng};

/// Variantes de forma: 3 números de cimas por 4 números de barrancos.
pub(crate) const SHAPE_VARIANTS: u32 = 12;
/// Parte del macizo que comparten las montañas de varias cimas.
const SHARED_BODY: f32 = 0.75;

/// Huecos de la caché de formas de cada hilo (potencia de dos, `2^6`).
const CACHE_SLOTS: usize = 64;

/// Posición, radio y variante de un sitio: todo de lo que depende su forma.
type ShapeKey = [u32; 4];

thread_local! {
    /// Sin `Drop`: descargar el plugin no deja destructores de hilo pendientes.
    static CACHE: RefCell<[Option<(ShapeKey, MountainShape)>; CACHE_SLOTS]> =
        const { RefCell::new([None; CACHE_SLOTS]) };
}

/// Forma de una montaña concreta.
#[derive(Clone, Copy)]
pub(crate) struct MountainShape {
    radius: f32,
    sin: f32,
    cos: f32,
    /// Semieje menor respecto al mayor.
    aspect: f32,
    /// Entrantes de la costa: `(amplitud, fase)` de tres armónicos.
    coast: [(f32, f32); 3],
    /// Asimetría: cuánto se encoge un costado y cuál.
    lean: (f32, f32),
    /// Exponentes del perfil: meseta frente a ladera llena.
    steep: f32,
    full: f32,
    /// Cimas (1 a 3) y las secundarias: `(centro, radio, altura)` en radios.
    peaks: usize,
    extra: [(Vec2, f32, f32); 2],
    /// Barrancos entre aristas: número, hondura y fase.
    gullies: f32,
    depth: f32,
    phase: f32,
}

impl MountainShape {
    /// Forma de `site`, construida una sola vez por hilo mientras siga en la
    /// caché.
    pub(crate) fn of(site: &Site) -> Self {
        let key = [site.pos.x, site.pos.y, site.radius, site.ridge].map(f32::to_bits);
        let mixed = key[0].wrapping_mul(31) ^ key[1].wrapping_mul(17) ^ key[2] ^ key[3];
        let slot = (mixed.wrapping_mul(0x9e37_79b9) >> 26) as usize;
        CACHE.with_borrow_mut(|cache| match &cache[slot] {
            Some((cached, shape)) if *cached == key => *shape,
            _ => {
                let shape = Self::new(site);
                cache[slot] = Some((key, shape));
                shape
            }
        })
    }

    fn new(site: &Site) -> Self {
        let slot =
            ((site.ridge.clamp(0.0, 1.0) * SHAPE_VARIANTS as f32) as u32).min(SHAPE_VARIANTS - 1);
        let mut rng = footprint_rng(site);
        let tau = std::f32::consts::TAU;
        let (sin, cos) = rng.range_f32(0.0, tau).sin_cos();
        let aspect = rng.range_f32(0.55, 0.95);
        let coast = [0.12, 0.08, 0.05].map(|most| {
            let amplitude = rng.range_f32(most * 0.4, most);
            (amplitude, rng.range_f32(0.0, tau))
        });
        let lean = (rng.range_f32(0.05, 0.22), rng.range_f32(0.0, tau));
        let steep = rng.range_f32(2.0, 3.0);
        let full = rng.range_f32(1.5, 2.0);
        // Las cimas secundarias van a los dos lados del eje mayor.
        let extra = [0.0, std::f32::consts::PI].map(|side| {
            let heading = side + rng.range_f32(-0.5, 0.5);
            let center = Vec2::from_angle(heading) * rng.range_f32(0.3, 0.45);
            (center, rng.range_f32(0.3, 0.4), rng.range_f32(0.75, 0.95))
        });
        Self {
            radius: site.radius,
            sin,
            cos,
            aspect,
            coast,
            lean,
            steep,
            full,
            peaks: 1 + (slot % 3) as usize,
            extra,
            gullies: (2 + slot / 3) as f32,
            depth: rng.range_f32(0.12, 0.28),
            phase: rng.range_f32(0.0, tau),
        }
    }

    fn local(&self, dx: f32, dz: f32) -> Vec2 {
        Vec2::new(
            dx * self.cos + dz * self.sin,
            -dx * self.sin + dz * self.cos,
        )
    }

    /// Distancia normalizada al pie (`1` = borde) desde el centro.
    pub(crate) fn dist(&self, dx: f32, dz: f32) -> f32 {
        if self.radius <= 1.0e-4 {
            return f32::INFINITY;
        }
        let p = self.local(dx, dz);
        let distance = p.length();
        let angle = p.y.atan2(p.x);
        let (sin, cos) = angle.sin_cos();
        let ellipse = self.aspect / (self.aspect * cos).hypot(sin);
        let mut shore = 1.0;
        for ((amplitude, phase), waves) in self.coast.iter().zip([2.0, 3.0, 5.0]) {
            shore -= amplitude * (0.5 - 0.5 * (waves * angle + phase).sin());
        }
        let lean = 1.0 - self.lean.0 * (0.5 - 0.5 * (angle - self.lean.1).cos());
        // Nunca pasa de 1: la huella no sale del círculo del radio.
        let edge = ellipse * shore * lean;
        // Hacia la cima la huella se redondea: sin aristas juntas en el centro.
        let core = self.aspect.sqrt() * 0.8;
        let reach = core + (edge - core) * smoothstep(0.0, 0.7, distance / self.radius);
        distance / (self.radius * reach)
    }

    /// Altura relativa `0..=1` en un punto a distancia normalizada `t`.
    pub(crate) fn rise(&self, dx: f32, dz: f32, t: f32) -> f32 {
        let t = t.max(0.0);
        let flank = (1.0 - t.powf(self.steep)).max(0.0).powf(self.full);
        let p = self.local(dx, dz);
        let mut height = flank;
        if self.peaks > 1 {
            height = flank * SHARED_BODY;
            let envelope = (1.0 - t.powi(4)).max(0.0);
            let u = p / self.radius;
            let summit = (Vec2::ZERO, 0.55, 1.0);
            for &(center, radius, amplitude) in
                std::iter::once(&summit).chain(&self.extra[..self.peaks - 1])
            {
                let d = u.distance(center) / radius;
                if d < 1.0 {
                    let cone = (1.0 - d * d).powi(2);
                    height += (1.0 - height) * amplitude * cone * envelope;
                }
            }
        }
        let angle = p.y.atan2(p.x);
        let wave = (self.gullies * angle + self.phase).cos();
        let gully = self.depth * (0.5 - 0.5 * wave);
        // En las montañas grandes, barrancos menores que serpentean entre los
        // grandes y marcan aristas.
        let fine = (self.gullies * 3.0 * angle + self.phase * 2.0 + t * 7.0).cos();
        let ribs = 0.07 * (0.5 - 0.5 * fine) * smoothstep(20.0, 60.0, self.radius);
        height * (1.0 - (gully + ribs) * smoothstep(0.1, 0.55, t))
    }
}
