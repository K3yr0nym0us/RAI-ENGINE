//! Configuración del generador de mundos: dimensiones, resolución, features con
//! cantidades máximas y parámetros por elemento.
//!
//! El esquema usa camelCase en serde para alinearse 1:1 con el catálogo de comandos
//! del editor (`engineCommandCatalog.ts`) y con la sección `worldGen3d` del manifest.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Metros de las llanuras por encima del fondo del volumen (hueco para cuevas).
///
/// No escala con `bounds.height`: ese techo es para montañas y cuevas. El
/// offset de escena resta esta cota para que las llanuras queden en y = 0.
pub const TERRAIN_PLAINS_CLEARANCE: f32 = 6.0;

/// Superficie más baja permitida, en metros. El valor de partida era `min_height = 4`
/// para que el terreno que no es cueva no cruce el fondo del volumen.
pub const TERRAIN_FLOOR: f32 = 2.0;

/// Altura Y de las llanuras en el volumen de generación.
#[inline]
#[must_use]
pub const fn plains_height() -> f32 {
    TERRAIN_FLOOR + TERRAIN_PLAINS_CLEARANCE
}

/// Límites de dimensiones del mundo (metros). Son límites duros: el planificador y
/// el campo de densidad clampan todo a estos valores.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldBounds {
    /// Ancho máximo del mundo en el eje X (metros).
    pub width: f32,
    /// Largo máximo del mundo en el eje Z (metros).
    pub length: f32,
    /// Altura máxima del mundo en el eje Y (metros).
    pub height: f32,
    /// Ancho visible (0 = usar `width`). El área generada puede ser mayor para
    /// crecer por una cara sin regenerar; el grade y los rasgos se escalan a
    /// este tamaño.
    #[serde(default)]
    pub visible_width: f32,
    /// Largo visible (0 = usar `length`).
    #[serde(default)]
    pub visible_length: f32,
    /// Esquina mínima del mundo visible dentro del área generada (m).
    #[serde(default)]
    pub visible_offset_x: f32,
    #[serde(default)]
    pub visible_offset_z: f32,
}

impl Default for WorldBounds {
    fn default() -> Self {
        Self {
            width: 256.0,
            length: 256.0,
            height: 72.0,
            visible_width: 0.0,
            visible_length: 0.0,
            visible_offset_x: 0.0,
            visible_offset_z: 0.0,
        }
    }
}

impl WorldBounds {
    /// Traslación nominal: centra el ancho pedido y apoya las llanuras en y = 0.
    /// El engine recentra la huella real (la rejilla redondeada a chunks).
    #[must_use]
    pub fn scene_offset(self) -> Vec3 {
        Vec3::new(-self.width * 0.5, -plains_height(), -self.length * 0.5)
    }

    /// Radio del disco que el rectángulo cubre entero (el mundo es circular).
    #[must_use]
    pub fn radius(self) -> f32 {
        self.width.min(self.length) * 0.5
    }

    /// Valida los invariantes de dimensiones.
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Espejo de los límites del sidebar del motor (`world_bounds.rs`):
        // MIN_WORLD_FACE_3D*2 / MAX_WORLD_FACE_3D*2 y MIN/MAX_WORLD_HEIGHT_3D.
        // El motor no importa este crate; mantener ambos valores sincronizados
        // es responsabilidad de estos comentarios cruzados.
        const MIN_DIM: f32 = 30.0;
        const MAX_DIM: f32 = 2000.0;
        const MIN_HEIGHT: f32 = 48.0;
        const MAX_HEIGHT: f32 = 640.0;
        for (name, value) in [("width", self.width), ("length", self.length)] {
            if !value.is_finite() || !(MIN_DIM..=MAX_DIM).contains(&value) {
                return Err(ConfigError::InvalidField {
                    field: format!("bounds.{name}"),
                    reason: format!(
                        "debe estar entre {MIN_DIM} y {MAX_DIM} metros (tamaño 30–2000)"
                    ),
                });
            }
        }
        if !self.height.is_finite() || !(MIN_HEIGHT..=MAX_HEIGHT).contains(&self.height) {
            return Err(ConfigError::InvalidField {
                field: "bounds.height".to_string(),
                reason: format!("debe estar entre {MIN_HEIGHT} y {MAX_HEIGHT} metros"),
            });
        }
        for (name, value) in [
            ("visibleWidth", self.visible_width),
            ("visibleLength", self.visible_length),
        ] {
            if value > 0.0 && (!value.is_finite() || !(1.0..=MAX_DIM).contains(&value)) {
                return Err(ConfigError::InvalidField {
                    field: format!("bounds.{name}"),
                    reason: format!("debe ser 0 (usar el área) o estar entre 1 y {MAX_DIM}"),
                });
            }
        }
        Ok(())
    }
}

/// Resolución de generación geométrica.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Resolution {
    /// Tamaño de voxel en metros. Valores menores = más detalle = más coste.
    pub voxel_size: f32,
    /// LOD por anillos de distancia. Lo lee el engine (`WgResolutionLite` en
    /// `config_3d/worldgen/mod.rs`) al asignar el nivel de cada chunk; el
    /// editor lo envía siempre. El default `false` mantiene LOD 0.
    pub lod_enabled: bool,
}

impl Default for Resolution {
    fn default() -> Self {
        Self {
            voxel_size: 1.0,
            lod_enabled: false,
        }
    }
}

/// Config base compartida por features geográficos localizables.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureConfig {
    /// Activación individual de la característica ("Agregar").
    pub enabled: bool,
    /// Cantidad máxima de apariciones (límite duro del planificador).
    pub max_count: u32,
    /// Tamaño mínimo (radio o longitud mínima, metros, según feature).
    pub min_size: f32,
    /// Tamaño máximo.
    pub max_size: f32,
    /// Separación mínima entre instancias de la misma feature (metros).
    pub min_separation: f32,
}

impl FeatureConfig {
    /// Valores razonables por defecto, deshabilitado.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            max_count: 10,
            min_size: 20.0,
            max_size: 60.0,
            min_separation: 40.0,
        }
    }

    fn validate(&self, field: &str) -> Result<(), ConfigError> {
        if self.max_count > MAX_FEATURE_COUNT {
            return Err(ConfigError::InvalidField {
                field: format!("{field}.maxCount"),
                reason: format!("no puede superar {MAX_FEATURE_COUNT}"),
            });
        }
        if self.min_size < 0.0 || self.max_size <= 0.0 || self.min_size > self.max_size {
            return Err(ConfigError::InvalidField {
                field: format!("{field}.minSize/maxSize"),
                reason: "minSize debe ser >= 0 y <= maxSize, y maxSize > 0".to_string(),
            });
        }
        if self.min_separation < 0.0 {
            return Err(ConfigError::InvalidField {
                field: format!("{field}.minSeparation"),
                reason: "no puede ser negativa".to_string(),
            });
        }
        Ok(())
    }
}

impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_count: 10,
            min_size: 20.0,
            max_size: 60.0,
            min_separation: 40.0,
        }
    }
}

/// Límite duro global de instancias por feature.
pub const MAX_FEATURE_COUNT: u32 = 4_096;

/// Montañas: crestas ridged sobre el heightfield.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MountainsConfig {
    /// Campos comunes (activación, máximo, tamaños, separación).
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Altura máxima de las montañas generadas (metros).
    pub max_height: f32,
    /// Afilado de la cresta (`pow(1 - |n|, k)`; mayor = más afilada).
    pub sharpness: f32,
}

impl Default for MountainsConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: true,
                max_count: 6,
                min_size: 70.0,
                max_size: 160.0,
                min_separation: 140.0,
            },
            max_height: 72.0,
            sharpness: 1.8,
        }
    }
}

/// Colinas: FBM de media frecuencia sobre el heightfield.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HillsConfig {
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Altura máxima de las colinas (metros).
    pub max_height: f32,
}

impl Default for HillsConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: true,
                max_count: 10,
                min_size: 16.0,
                max_size: 28.0,
                min_separation: 50.0,
            },
            max_height: 8.0,
        }
    }
}

/// Valles: depresiones suaves excavadas en el heightfield.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ValleysConfig {
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Profundidad máxima del valle (metros).
    pub max_depth: f32,
}

impl Default for ValleysConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: true,
                max_count: 3,
                min_size: 40.0,
                max_size: 80.0,
                min_separation: 90.0,
            },
            max_depth: 18.0,
        }
    }
}

/// Llanuras: zonas de baja amplitud (los biomas base ya las forman; esto fuerza
/// regiones planas dedicadas).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlainsConfig {
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Amplitud máxima del microdetalle permitido (metros).
    pub max_roughness: f32,
}

impl Default for PlainsConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: true,
                max_count: 3,
                min_size: 50.0,
                max_size: 110.0,
                min_separation: 80.0,
            },
            max_roughness: 1.5,
        }
    }
}

/// Acantilados: terrazas + overhangs por SDF de cápsulas con smooth-min.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CliffsConfig {
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Altura del salto del acantilado (metros).
    pub drop_height: f32,
}

impl Default for CliffsConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: false,
                max_count: 12,
                min_size: 30.0,
                max_size: 120.0,
                min_separation: 100.0,
            },
            drop_height: 18.0,
        }
    }
}

/// Lagos: cuencas con nivel de agua plano.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LakesConfig {
    #[serde(flatten)]
    pub base: FeatureConfig,
    /// Profundidad máxima del lago (metros).
    pub max_depth: f32,
}

impl Default for LakesConfig {
    fn default() -> Self {
        Self {
            base: FeatureConfig {
                enabled: true,
                max_count: 3,
                min_size: 16.0,
                max_size: 40.0,
                min_separation: 140.0,
            },
            max_depth: 14.0,
        }
    }
}

/// Ríos: random-walk descendente sobre el heightfield con cauce tallado.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RiversConfig {
    /// Activación individual de la característica.
    pub enabled: bool,
    /// Cantidad máxima de ríos.
    pub max_count: u32,
    /// Longitud mínima del río (metros).
    pub length_min: f32,
    /// Longitud máxima del río (metros).
    pub length_max: f32,
    /// Semiancho del cauce (metros).
    pub width: f32,
    /// Profundidad del cauce (metros).
    pub depth: f32,
}

impl Default for RiversConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_count: 2,
            length_min: 60.0,
            length_max: 180.0,
            width: 5.5,
            depth: 1.6,
        }
    }
}

impl RiversConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.max_count > MAX_FEATURE_COUNT {
            return Err(ConfigError::InvalidField {
                field: "rivers.maxCount".to_string(),
                reason: format!("no puede superar {MAX_FEATURE_COUNT}"),
            });
        }
        if self.length_min <= 0.0 || self.length_min > self.length_max {
            return Err(ConfigError::InvalidField {
                field: "rivers.lengthMin/lengthMax".to_string(),
                reason: "lengthMin debe ser > 0 y <= lengthMax".to_string(),
            });
        }
        if self.width <= 0.0 || self.depth <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "rivers.width/depth".to_string(),
                reason: "deben ser positivos".to_string(),
            });
        }
        Ok(())
    }
}

/// Cuevas: túneles-gusano con entradas en superficie, rooms y carving reductivo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CavesConfig {
    /// Activación individual de la característica.
    pub enabled: bool,
    /// Cantidad máxima de sistemas de cuevas.
    pub max_count: u32,
    /// Profundidad mínima de los túneles bajo la superficie (metros).
    pub depth_min: f32,
    /// Profundidad máxima de los túneles bajo la superficie (metros).
    pub depth_max: f32,
    /// Radio base de los túneles (metros).
    pub radius: f32,
    /// Probabilidad de room por segmento `[0, 1]`.
    pub room_chance: f32,
    /// Segmentos por túnel.
    pub segments: u32,
}

impl Default for CavesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_count: 8,
            depth_min: 8.0,
            depth_max: 36.0,
            radius: 3.0,
            room_chance: 0.18,
            segments: 18,
        }
    }
}

impl CavesConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.max_count > MAX_FEATURE_COUNT {
            return Err(ConfigError::InvalidField {
                field: "caves.maxCount".to_string(),
                reason: format!("no puede superar {MAX_FEATURE_COUNT}"),
            });
        }
        if self.depth_min <= 0.0 || self.depth_min > self.depth_max {
            return Err(ConfigError::InvalidField {
                field: "caves.depthMin/depthMax".to_string(),
                reason: "depthMin debe ser > 0 y <= depthMax".to_string(),
            });
        }
        if self.radius <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "caves.radius".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        if !(0.0..=1.0).contains(&self.room_chance) {
            return Err(ConfigError::InvalidField {
                field: "caves.roomChance".to_string(),
                reason: "debe estar entre 0 y 1".to_string(),
            });
        }
        if self.segments == 0 || self.segments > 256 {
            return Err(ConfigError::InvalidField {
                field: "caves.segments".to_string(),
                reason: "debe estar entre 1 y 256".to_string(),
            });
        }
        Ok(())
    }
}

/// Cascadas: detección de saltos de río; el plugin solo produce datos espaciales.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WaterfallsConfig {
    /// Activación individual de la característica.
    pub enabled: bool,
    /// Cantidad máxima de cascadas detectadas.
    pub max_count: u32,
    /// Salto mínimo de altura para considerar cascada (metros).
    pub min_drop: f32,
}

impl Default for WaterfallsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_count: 3,
            min_drop: 6.0,
        }
    }
}

impl WaterfallsConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.max_count > MAX_FEATURE_COUNT {
            return Err(ConfigError::InvalidField {
                field: "waterfalls.maxCount".to_string(),
                reason: format!("no puede superar {MAX_FEATURE_COUNT}"),
            });
        }
        if self.min_drop <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "waterfalls.minDrop".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        Ok(())
    }
}

/// Biomas activables individualmente. La mezcla por altura/pendiente decide el
/// material de superficie (splat) de cada punto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BiomesConfig {
    pub forest: bool,
    pub desert: bool,
    pub grassland: bool,
    pub snow: bool,
    pub volcanic: bool,
    /// Porcentaje del mundo por bioma. Sin él, el reparto sale del clima
    /// (temperatura + humedad, nieve por altitud).
    pub shares: Option<BiomeShares>,
}

impl Default for BiomesConfig {
    fn default() -> Self {
        Self {
            forest: true,
            desert: true,
            grassland: true,
            snow: true,
            volcanic: true,
            shares: None,
        }
    }
}

/// Porcentaje de superficie (0–100) por bioma. Solo cuentan los activos; si no
/// suman 100 se reparten en proporción.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BiomeShares {
    pub grassland: u8,
    pub forest: u8,
    pub desert: u8,
    pub snow: u8,
    pub volcanic: u8,
}

/// Forma añadida por versiones posteriores del generador.
///
/// Un mundo guardado se regenera desde su configuración: lo que cambie la forma
/// va detrás de `version`, para que los mundos antiguos no cambien al reabrir.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TerrainConfig {
    /// `1` (o ausente) = terreno original; `2` = admite las opciones siguientes.
    pub version: u32,
    /// Fuerza del relieve de 1–10 m por bioma, `0..=2`.
    pub relief: f32,
    /// Ruido deformado y erosión de agua y taludes, `0..=2`.
    pub erosion: f32,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            version: 1,
            relief: 1.0,
            erosion: 0.0,
        }
    }
}

impl TerrainConfig {
    /// Fuerza efectiva de la erosión (`0` en mundos de la versión 1).
    #[must_use]
    pub fn erosion_strength(&self) -> f32 {
        if self.version >= 2 && self.erosion.is_finite() {
            self.erosion.clamp(0.0, 2.0)
        } else {
            0.0
        }
    }

    /// Fuerza efectiva del relieve (`0` en mundos de la versión 1).
    #[must_use]
    pub fn relief_strength(&self) -> f32 {
        if self.version >= 2 && self.relief.is_finite() {
            self.relief.clamp(0.0, 2.0)
        } else {
            0.0
        }
    }
}

/// Configuración raíz de generación de un mundo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldGenConfig {
    /// Seed de generación determinista. La misma seed + config produce
    /// exactamente el mismo mundo.
    pub seed: u32,
    /// Límites de dimensiones del mundo.
    pub bounds: WorldBounds,
    /// Resolución geométrica.
    pub resolution: Resolution,
    /// Montañas.
    pub mountains: MountainsConfig,
    /// Colinas.
    pub hills: HillsConfig,
    /// Valles.
    pub valleys: ValleysConfig,
    /// Llanuras.
    pub plains: PlainsConfig,
    /// Acantilados.
    pub cliffs: CliffsConfig,
    /// Lagos.
    pub lakes: LakesConfig,
    /// Ríos.
    pub rivers: RiversConfig,
    /// Cuevas y sistemas subterráneos.
    pub caves: CavesConfig,
    /// Cascadas.
    pub waterfalls: WaterfallsConfig,
    /// Biomas activables.
    pub biomes: BiomesConfig,
    /// Forma añadida por versiones posteriores del generador.
    pub terrain: TerrainConfig,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            seed: 1,
            bounds: WorldBounds::default(),
            resolution: Resolution::default(),
            mountains: MountainsConfig::default(),
            hills: HillsConfig::default(),
            valleys: ValleysConfig::default(),
            plains: PlainsConfig::default(),
            cliffs: CliffsConfig::default(),
            lakes: LakesConfig::default(),
            rivers: RiversConfig::default(),
            caves: CavesConfig::default(),
            waterfalls: WaterfallsConfig::default(),
            biomes: BiomesConfig::default(),
            terrain: TerrainConfig::default(),
        }
    }
}

impl WorldGenConfig {
    /// Valida todos los invariantes. El planificador solo acepta configs validadas.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.bounds.validate()?;
        if self.resolution.voxel_size < 0.25 || self.resolution.voxel_size > 4.0 {
            return Err(ConfigError::InvalidField {
                field: "resolution.voxelSize".to_string(),
                reason: "debe estar entre 0.25 y 4.0 metros".to_string(),
            });
        }
        self.mountains.base.validate("mountains")?;
        self.hills.base.validate("hills")?;
        self.valleys.base.validate("valleys")?;
        self.plains.base.validate("plains")?;
        self.cliffs.base.validate("cliffs")?;
        self.lakes.base.validate("lakes")?;
        self.rivers.validate()?;
        self.caves.validate()?;
        self.waterfalls.validate()?;
        if self.mountains.base.enabled && self.mountains.max_height <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "mountains.maxHeight".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        if self.mountains.base.enabled && self.mountains.sharpness < 0.0 {
            return Err(ConfigError::InvalidField {
                field: "mountains.sharpness".to_string(),
                reason: "no puede ser negativo".to_string(),
            });
        }
        if self.hills.base.enabled && self.hills.max_height <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "hills.maxHeight".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        if self.valleys.base.enabled && self.valleys.max_depth <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "valleys.maxDepth".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        if self.plains.base.enabled && self.plains.max_roughness < 0.0 {
            return Err(ConfigError::InvalidField {
                field: "plains.maxRoughness".to_string(),
                reason: "no puede ser negativo".to_string(),
            });
        }
        if self.cliffs.base.enabled && self.cliffs.drop_height <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "cliffs.dropHeight".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        if let Some(shares) = self.biomes.shares {
            let values = [
                shares.grassland,
                shares.forest,
                shares.desert,
                shares.snow,
                shares.volcanic,
            ];
            if values.iter().any(|value| *value > 100) {
                return Err(ConfigError::InvalidField {
                    field: "biomes.shares".to_string(),
                    reason: "cada porcentaje debe estar entre 0 y 100".to_string(),
                });
            }
        }
        if self.lakes.base.enabled && self.lakes.max_depth <= 0.0 {
            return Err(ConfigError::InvalidField {
                field: "lakes.maxDepth".to_string(),
                reason: "debe ser positivo".to_string(),
            });
        }
        Ok(())
    }

    /// Número de chunks en X y Z que cubren los límites del mundo.
    ///
    /// Los chunks se indexan en unidades de CHUNK_SIZE voxels; los bordes del mundo
    /// se completan con chunks parciales.
    #[must_use]
    pub fn chunk_count_xz(&self, chunk_size_voxels: u32) -> (u32, u32) {
        let chunks_x = (self.bounds.width / (chunk_size_voxels as f32 * self.resolution.voxel_size))
            .ceil() as u32;
        let chunks_z = (self.bounds.length
            / (chunk_size_voxels as f32 * self.resolution.voxel_size))
            .ceil() as u32;
        (chunks_x.max(1), chunks_z.max(1))
    }

    /// Altura máxima en chunks Y que pueden contener terreno.
    #[must_use]
    pub fn max_chunk_y(&self, chunk_size_voxels: u32) -> u32 {
        (self.bounds.height / (chunk_size_voxels as f32 * self.resolution.voxel_size)).ceil() as u32
    }
}

/// Error de validación de configuración.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigError {
    /// Un campo no cumple sus invariantes.
    InvalidField {
        /// Ruta del campo en el esquema camelCase.
        field: String,
        /// Descripción del problema.
        reason: String,
    },
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidField { field, reason } => write!(f, "campo invalido '{field}': {reason}"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::{WorldBounds, plains_height};

    #[test]
    fn scene_offset_centers_the_footprint_and_seats_the_ground() {
        let bounds = WorldBounds {
            width: 200.0,
            length: 100.0,
            height: 80.0,
            ..WorldBounds::default()
        };
        let offset = bounds.scene_offset();
        assert_eq!(offset.x, -100.0);
        assert_eq!(offset.z, -50.0);
        assert!((offset.y + plains_height()).abs() < 1.0e-4);
    }
}
