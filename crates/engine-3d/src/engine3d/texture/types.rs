use std::sync::Arc;

use rai_engine_core::assets::TextureFormat;

use super::array::TextureArray;
use super::mips::{layer_mip_chain_base_side, mip_level_count};

/// Índice de capa en el array de texturas compartido (group 1 del shader).
pub type TextureLayer = u32;

/// Lado del array GPU reservado para albedos de modelo que superan el tamaño estándar.
/// El shader sigue leyendo la capa directa (`v_tex.x`): se enlaza un segundo set de
/// descriptores con esta imagen, sin cambiar el shader ni el índice de capa.
pub const MODEL_TEXTURE_SIZE: u32 = 4096;

/// Lado del array para un tope de tier: potencia de 2, acotado a
/// `[4, MODEL_TEXTURE_SIZE]`. Evita el caso anterior, en el que todo se subía a
/// 4K aunque el tier pidiera 512 (escalado ×8 de lado = ×64 de memoria).
pub fn array_side_for_cap(cap: u32) -> u32 {
    cap.clamp(4, MODEL_TEXTURE_SIZE).next_power_of_two()
}

/// Lado del array **estándar** para un tope de tier: sigue al tier pero nunca
/// pasa de `TEXTURE_SIZE`. Las texturas con lado efectivo > 1024 se enrutan al
/// array de modelos (`pack_texture_layer`/`pack_texture_chain_layer`), así que
/// reservar 2048/4096 aquí solo escalaría hacia arriba todo el array estándar.
pub fn standard_array_side_for_cap(cap: u32) -> u32 {
    array_side_for_cap(cap.min(TextureArray::TEXTURE_SIZE))
}

/// Semántica de una textura de material: decide a qué array de bloques va cuando
/// el tier la sube por encima de `TEXTURE_SIZE`. Los normal maps tienen array
/// propio en BC5 (guarda `x`/`y`; la `z` se reconstruye en el shader).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaterialTextureKind {
    /// Albedo, MR, AO y emisivo: array estándar o de modelos (BC7).
    Color,
    /// Normal maps: array de normales (BC5) cuando son hi-res.
    Normal,
}

/// Array al que va una textura de material con el tope de tier actual.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaterialArrayTarget {
    Standard,
    Model,
    Normal,
}

/// Decisión pura (sin GPU) del array de una textura de material: por encima de
/// `TEXTURE_SIZE` los normal maps se separan en el array BC5 y el resto sigue en
/// el de modelos. Con tier Low (tope ≤ 1024) todo cae en el array estándar RGBA,
/// así que ese tier no crea los arrays de bloques ni cambia de aspecto.
pub fn material_array_target(
    kind: MaterialTextureKind,
    source_side: u32,
    cap: u32,
) -> MaterialArrayTarget {
    if source_side.min(cap) > TextureArray::TEXTURE_SIZE {
        match kind {
            MaterialTextureKind::Normal => MaterialArrayTarget::Normal,
            MaterialTextureKind::Color => MaterialArrayTarget::Model,
        }
    } else {
        MaterialArrayTarget::Standard
    }
}

/// Decisión pura del cambio de tier: una textura cacheada hay que volver a
/// subirla cuando su resolución efectiva no es la que pide el tier para su
/// origen (`min(origen, tope)`), o cuando nunca se subió (`None`). El `None` de
/// `effective_side` cubre las capas de los arrays de bloques que `resize_side`
/// dejó en blanco: se invalidan a propósito para que el repack las rellene.
pub fn needs_tier_repack(source_side: Option<u32>, effective_side: Option<u32>, cap: u32) -> bool {
    match (source_side, effective_side) {
        (Some(source), Some(effective)) => effective != source.min(cap.max(1)),
        _ => true,
    }
}

/// Lado del array **intermedio** de bloques. Existe para las cadenas hi-res que
/// no caben en el array principal del tier: con el tier en Ultra (4096) una
/// fuente 2K no se puede subir al array 4K (BC7/BC5 no se escalan) y tampoco se
/// debe reescalar hacia arriba. El intermedio las guarda tal cual.
pub const MID_TEXTURE_SIZE: u32 = 2048;

/// Bit alto usado como MARCA en los valores de capa que viajan por `tex_layers`,
/// `texture_path_layers` y `part_tex_layers`. Los números de capa Vulkan reales
/// caben en 8 bits (`MAX_LAYERS = 256`), así que marcar las capas de los arrays de
/// bloques evita que colisionen con las del estándar en búsquedas por valor
/// (`iter().position()`).
pub const HI_RES_LAYER_TAG: u32 = 0x8000_0000;

/// Marca de las capas del array intermedio (2048). Es un bit distinto del de las
/// del array principal: una capa `5` del intermedio y una `5` del principal son
/// valores diferentes y no se confunden al re-apuntar ni al buscar por valor.
pub const MID_RES_LAYER_TAG: u32 = 0x4000_0000;

/// Marca de las capas de los arrays de normales (principal o intermedio). El
/// número de capa solo es único DENTRO de un array, pero `swap_texture_layer`
/// recambia por valor en todas las referencias: sin esta marca, la capa
/// `HI_RES|3` del array de modelos y la `HI_RES|3` del de normales son el mismo
/// valor y el recambio de una pisa la otra. El array de normales es otro
/// espacio de nombres y la marca lo separa.
pub const NORMAL_ARRAY_LAYER_TAG: u32 = 0x2000_0000;

/// Máscara de todas las marcas de array de bloques.
pub const BLOCK_ARRAY_LAYER_TAGS: u32 =
    HI_RES_LAYER_TAG | MID_RES_LAYER_TAG | NORMAL_ARRAY_LAYER_TAG;

/// Etiqueta una capa del array principal de modelos (lado del tier).
pub fn tag_hi_res_layer(layer: u32) -> u32 {
    layer | HI_RES_LAYER_TAG
}

/// Etiqueta una capa del array intermedio de modelos (2048).
pub fn tag_mid_res_layer(layer: u32) -> u32 {
    layer | MID_RES_LAYER_TAG
}

/// Etiqueta una capa del array de normales (principal o intermedio).
pub fn tag_normal_layer(slot: BlockArraySlot, layer: u32) -> u32 {
    let slot_tag = match slot {
        BlockArraySlot::Main => HI_RES_LAYER_TAG,
        BlockArraySlot::Mid => MID_RES_LAYER_TAG,
    };
    layer | NORMAL_ARRAY_LAYER_TAG | slot_tag
}

/// Etiqueta una capa del array concreto (semántica + slot). Es el único punto
/// que decide la marca: dos arrays distintos nunca comparten un valor.
pub fn tag_block_layer(kind: MaterialTextureKind, slot: BlockArraySlot, layer: u32) -> u32 {
    match kind {
        MaterialTextureKind::Color => match slot {
            BlockArraySlot::Main => tag_hi_res_layer(layer),
            BlockArraySlot::Mid => tag_mid_res_layer(layer),
        },
        MaterialTextureKind::Normal => tag_normal_layer(slot, layer),
    }
}

/// Recupera el número de capa Vulkan real (sin marcas).
pub fn untag_layer(layer: u32) -> u32 {
    layer & !BLOCK_ARRAY_LAYER_TAGS
}

/// Array de bloques al que pertenece una capa marcada.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum BlockArraySlot {
    /// Array principal, del lado del tier.
    Main,
    /// Array intermedio, 2048 fijo.
    Mid,
}

/// Array de una capa por sus marcas (`None` = array estándar RGBA).
pub fn layer_block_array_slot(layer: u32) -> Option<BlockArraySlot> {
    if layer & HI_RES_LAYER_TAG != 0 {
        Some(BlockArraySlot::Main)
    } else if layer & MID_RES_LAYER_TAG != 0 {
        Some(BlockArraySlot::Mid)
    } else {
        None
    }
}

/// ¿La capa marcada se puede re-subir en su sitio en un array con
/// `packed_layers` capas empaquetadas? Los números de capa válidos son
/// `1..packed_layers`: una capa de la imagen anterior a un cambio de lado (o de
/// otro array) no debe llegar al validador de `reupload_chain_source`.
pub fn layer_is_packed(layer: u32, packed_layers: u32) -> bool {
    layer_block_array_slot(layer).is_some()
        && untag_layer(layer) != 0
        && untag_layer(layer) < packed_layers
}

/// Array del que lee el albedo un lote del forward: el estándar, el principal
/// del tier o el intermedio de 2048.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum AlbedoArray {
    #[default]
    Standard,
    Main,
    Mid,
}

impl AlbedoArray {
    pub fn from_layer(layer: u32) -> Self {
        match layer_block_array_slot(layer) {
            Some(BlockArraySlot::Main) => Self::Main,
            Some(BlockArraySlot::Mid) => Self::Mid,
            None => Self::Standard,
        }
    }

    /// `true` si el albedo vive en un array de bloques (no en el estándar).
    pub fn is_block(self) -> bool {
        !matches!(self, Self::Standard)
    }
}

/// Elige el array de bloques de una cadena de lado `chain_side` con el tope de
/// tier `cap`: el principal si la cadena lo cubre, el intermedio si solo cubre
/// 2048. `None` = se sirve del array estándar (lado efectivo ≤ `TEXTURE_SIZE`) o
/// no hay array de su lado (entre 1025 y 2047): nunca se escala hacia arriba.
pub fn block_array_slot_for_chain(chain_side: u32, cap: u32) -> Option<BlockArraySlot> {
    if chain_side.min(cap) <= TextureArray::TEXTURE_SIZE {
        return None;
    }
    let main_side = array_side_for_cap(cap);
    if chain_side >= main_side {
        Some(BlockArraySlot::Main)
    } else if chain_side >= MID_TEXTURE_SIZE.min(main_side) {
        Some(BlockArraySlot::Mid)
    } else {
        None
    }
}

/// Papel de una textura de material: albedo (set 1 del forward) o mapa
/// (MR/AO/emisivo/normal, set 4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaterialTextureRole {
    Albedo,
    Map,
}

/// Array de bloques que le toca a una textura según su papel. Los mapas van
/// TODOS al intermedio cuando el tier pasa de 2048: el set 4 es único por frame
/// y no puede mezclar arrays entre componentes. Así una cadena 4K se sirve de
/// sus mips de 2K en el intermedio (sin re-codificar) y una 2K entra exacta.
/// El albedo sí elige por cadena: 4K al principal, 2K al intermedio.
pub fn block_array_slot_for_texture(
    role: MaterialTextureRole,
    chain_side: u32,
    cap: u32,
) -> Option<BlockArraySlot> {
    let slot = block_array_slot_for_chain(chain_side, cap)?;
    match role {
        MaterialTextureRole::Albedo => Some(slot),
        MaterialTextureRole::Map if cap > MID_TEXTURE_SIZE => Some(BlockArraySlot::Mid),
        MaterialTextureRole::Map => Some(slot),
    }
}

/// Resultado de resize + mips en CPU (precarga de modelos).
pub struct LayerMipChain {
    pub mips: Vec<Vec<u8>>,
    /// Lado de la base (potencia de 2, ≤ `MODEL_TEXTURE_SIZE`).
    pub side: u32,
}

/// Cadena de mips ya comprimida (bloques BC7 o BC5) tal como viene del `.raiasset`.
///
/// Permite llevar los bloques directos a la GPU: sin `bcdec_rs` a RGBA ni
/// `intel_tex_2` de vuelta a bloques. Solo la usan los assets horneados; los
/// importadores en caliente (glTF/FBX) siguen entregando RGBA y `layer_mips`.
#[derive(Clone, Debug)]
pub struct EncodedMipChain {
    /// Lado del mip 0 (cuadrado, potencia de 2).
    pub side: u32,
    /// Formato de los bloques: BC7 en el array de modelos (mapas de color) y BC5
    /// en el array de normales.
    pub format: TextureFormat,
    /// mip0..mipN consecutivos, con el tamaño de bloque de `format`.
    pub mips: Arc<Vec<Vec<u8>>>,
}

impl EncodedMipChain {
    /// `true` si `mips` es una cadena cuadrada completa de `side` con el tamaño
    /// de bloque exacto de `format` en cada nivel.
    pub fn is_valid(side: u32, format: TextureFormat, mips: &[Vec<u8>]) -> bool {
        if !(4..=MODEL_TEXTURE_SIZE).contains(&side) || !side.is_power_of_two() {
            return false;
        }
        if mips.len() != mip_level_count(side) as usize {
            return false;
        }
        let mut current = side;
        for mip in mips {
            if mip.len() != format.mip_len(current, current) {
                return false;
            }
            current = (current / 2).max(1);
        }
        true
    }

    /// Construye la cadena moviendo los mips (sin copiarlos). `None` si no es
    /// válida (ver `is_valid`).
    pub fn new(side: u32, format: TextureFormat, mips: Vec<Vec<u8>>) -> Option<Self> {
        Self::is_valid(side, format, &mips).then(|| Self {
            side,
            format,
            mips: Arc::new(mips),
        })
    }

    /// Niveles de mip de la cadena (mip0 incluido).
    pub fn levels(&self) -> u32 {
        self.mips.len() as u32
    }
}

/// Origen de una cadena de textura lista para subir al array: mips RGBA en CPU
/// o bloques ya comprimidos.
#[derive(Clone, Copy)]
pub enum TextureChainSource<'a> {
    /// Mips RGBA8 (importadores en caliente, arrays RGBA y texturas pequeñas).
    Rgba(&'a [Vec<u8>]),
    /// Cadena comprimida del `.raiasset` (BC7 o BC5). No se decodifica si el
    /// array tiene el mismo formato de bloque.
    Encoded(&'a EncodedMipChain),
}

impl TextureChainSource<'_> {
    /// Lado del mip 0. `None` si la cadena RGBA no es cuadrada/potencia de 2.
    pub fn side(&self) -> Option<u32> {
        match self {
            TextureChainSource::Rgba(mips) => layer_mip_chain_base_side(mips),
            TextureChainSource::Encoded(chain) => Some(chain.side),
        }
    }
}
