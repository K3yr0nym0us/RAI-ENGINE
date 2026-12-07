//! Ruido procedural determinista para el generador de mundos.
//!
//! Envuelve [`fastnoise_lite::FastNoiseLite`]: el algoritmo (OpenSimplex2/S,
//! Perlin, Value, ValueCubic), las tablas de gradientes y los fractales (FBM,
//! Ridged, PingPong) los aporta el crate. Este módulo solo conserva el
//! constructor en cadena y el `Clone`/`Debug` que el crate no implementa.

use std::fmt;

use fastnoise_lite::FastNoiseLite;

pub use fastnoise_lite::{FractalType, NoiseType};

/// Configuración de un generador de ruido determinista.
pub struct Noise(FastNoiseLite);

impl Noise {
    /// Ruido OpenSimplex2 simple (sin octavas) con la seed indicada.
    #[must_use]
    pub fn new(seed: i32) -> Self {
        Self(FastNoiseLite::with_seed(seed))
    }

    /// Frecuencia del ruido (escala de coordenadas).
    #[must_use]
    pub fn frequency(mut self, frequency: f32) -> Self {
        self.0.set_frequency(Some(frequency));
        self
    }

    /// Tipo de ruido base.
    #[must_use]
    pub fn noise_type(mut self, noise_type: NoiseType) -> Self {
        self.0.set_noise_type(Some(noise_type));
        self
    }

    /// Configuración fractal; `FastNoiseLite` recalcula su normalización.
    #[must_use]
    pub fn fractal(
        mut self,
        fractal_type: FractalType,
        octaves: i32,
        gain: f32,
        weighted_strength: f32,
    ) -> Self {
        self.0.set_fractal_type(Some(fractal_type));
        self.0.set_fractal_octaves(Some(octaves.max(1)));
        self.0.set_fractal_gain(Some(gain));
        self.0
            .set_fractal_weighted_strength(Some(weighted_strength));
        self
    }

    /// Lacunarity: multiplicador de frecuencia por octava (2.0 por defecto).
    #[must_use]
    pub fn lacunarity(mut self, lacunarity: f32) -> Self {
        self.0.set_fractal_lacunarity(Some(lacunarity));
        self
    }

    /// Fuerza del ping-pong (solo con [`FractalType::PingPong`]).
    #[must_use]
    pub fn ping_pong_strength(mut self, strength: f32) -> Self {
        self.0.set_fractal_ping_pong_strength(Some(strength));
        self
    }

    /// Muestreo 2D del ruido en la coordenada indicada (resultado en `[-1, 1]`).
    #[must_use]
    pub fn get2(&self, x: f32, y: f32) -> f32 {
        self.0.get_noise_2d(x, y)
    }

    /// Muestreo 3D del ruido en la coordenada indicada (resultado en `[-1, 1]`).
    #[must_use]
    pub fn get3(&self, x: f32, y: f32, z: f32) -> f32 {
        self.0.get_noise_3d(x, y, z)
    }
}

/// `FastNoiseLite` no implementa `Clone`: se reconstruye desde su configuración
/// pública. El estado derivado (rotación 3D, normalización fractal) lo recalculan
/// los propios setters.
impl Clone for Noise {
    fn clone(&self) -> Self {
        let src = &self.0;
        let mut clone = FastNoiseLite::with_seed(src.seed);
        clone.set_noise_type(Some(src.noise_type));
        clone.set_rotation_type_3d(Some(src.rotation_type_3d));
        clone.set_frequency(Some(src.frequency));
        clone.set_fractal_type(Some(src.fractal_type));
        clone.set_fractal_octaves(Some(src.octaves));
        clone.set_fractal_lacunarity(Some(src.lacunarity));
        clone.set_fractal_gain(Some(src.gain));
        clone.set_fractal_weighted_strength(Some(src.weighted_strength));
        clone.set_fractal_ping_pong_strength(Some(src.ping_pong_strength));
        clone.set_cellular_distance_function(Some(src.cellular_distance_function));
        clone.set_cellular_return_type(Some(src.cellular_return_type));
        clone.set_cellular_jitter(Some(src.cellular_jitter_modifier));
        clone.set_domain_warp_type(Some(src.domain_warp_type));
        clone.set_domain_warp_amp(Some(src.domain_warp_amp));
        Self(clone)
    }
}

/// `FastNoiseLite` no implementa `Debug`; se muestran solo los parámetros
/// configurados (sus tablas internas no aportan nada al log).
impl fmt::Debug for Noise {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Noise")
            .field("seed", &self.0.seed)
            .field("frequency", &self.0.frequency)
            .field("noise_type", &self.0.noise_type)
            .field("fractal_type", &self.0.fractal_type)
            .field("octaves", &self.0.octaves)
            .field("gain", &self.0.gain)
            .finish()
    }
}
