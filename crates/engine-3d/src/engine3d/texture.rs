use std::collections::HashSet;
use std::sync::Arc;

use ash::vk;

use rai_engine_core::assets::TextureFormat;

use crate::engine3d::vulkan::{GpuImage, SharedGpu, VulkanError};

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
/// bloques evita que colisionen con las legacy en búsquedas por valor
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

/// Array GPU `texture_2d_array`: una capa por material, UV [0,1] en el mesh.
/// El array vive en un único `GpuImage` (Vista 2D_ARRAY, todas las capas + mips).
pub struct TextureArray {
    /// Imagen que leen los descriptores. En un array de bloques con cambio de
    /// lado pendiente sigue siendo la del tier anterior hasta que el repack
    /// termina (`staged` contiene la nueva).
    image: GpuImage,
    width: u32,
    height: u32,
    max_layers: u32,
    next_layer: u32,
    /// Tope global de resolución de origen (`TextureGraphicsTier`). Toda textura
    /// que entra al array se reduce a este lado como máximo antes del resize.
    max_source_dim: u32,
    /// `R8G8B8A8_UNORM` (array estándar), `BC7_UNORM_BLOCK` (modelos) o
    /// `BC5_UNORM_BLOCK` (normal maps).
    format: vk::Format,
    /// Imagen del lado nuevo que recibe las capas del repack mientras `image`
    /// sigue enlazada. Solo la usan los arrays comprimidos: no admiten blit, así
    /// que recrear en el sitio obligaría a pintar de blanco todas las capas.
    staged: Option<GpuImage>,
    /// Capas que el repack ya subió a `staged`. Las que falten al activar son
    /// texturas que el job no cubre (embebidas del glTF) y se dejan en blanco,
    /// como hacía `resize_side` antes de diferir el enlace.
    staged_uploaded: HashSet<TextureLayer>,
    /// Capas empaquetadas de `image` cuando se creó `staged`: `next_layer` cuenta
    /// las de la imagen nueva y no sirve para copiar la enlazada.
    staged_bound_layers: u32,
    /// Imágenes ya sustituidas que se liberan unos frames después: alguna cola
    /// en vuelo puede seguir leyéndolas al terminar el repack.
    retired: Vec<(GpuImage, u8)>,
}

/// Frames que se conserva una imagen sustituida antes de destruirla.
const RETIRED_FRAMES: u8 = 3;

impl TextureArray {
    pub const TEXTURE_SIZE: u32 = 1024;
    /// Capacidad inicial: el array crece bajo demanda hasta `MAX_LAYERS`.
    pub const INITIAL_LAYERS: u32 = 32;
    /// Tope duro: el evento `TextureArrayExhausted` sigue disparándose aquí.
    pub const MAX_LAYERS: u32 = 256;

    pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
    /// Array de modelos: BC7 (bloques 4×4 de 16 B, un cuarto de memoria que RGBA8).
    pub const BC7_FORMAT: vk::Format = vk::Format::BC7_UNORM_BLOCK;
    /// Array de normales: BC5 (dos canales, mismos bloques de 16 B que BC7).
    /// El hardware devuelve los bytes crudos (`BC5_UNORM` no tiene variante sRGB)
    /// y el shader reconstruye la `z`.
    pub const BC5_FORMAT: vk::Format = vk::Format::BC5_UNORM_BLOCK;

    pub fn new(gpu: &SharedGpu) -> Result<Self, VulkanError> {
        Self::new_sized(gpu, Self::TEXTURE_SIZE, Self::INITIAL_LAYERS)
    }

    /// Crea el array estándar con el lado que pide el tier global
    /// (`standard_array_side_for_cap`): con Low son 512² por capa en vez de
    /// 1024², que se gastaban solo en escalar hacia arriba fuentes de 512.
    pub fn new_for_cap(gpu: &SharedGpu, cap: u32) -> Result<Self, VulkanError> {
        Self::new_sized(gpu, standard_array_side_for_cap(cap), Self::INITIAL_LAYERS)
    }

    /// Crea un array con lado y capacidad inicial arbitrarios. `new()` corresponde
    /// a `(TEXTURE_SIZE, INITIAL_LAYERS)`; los modelos >1024 usan `MODEL_TEXTURE_SIZE`.
    pub fn new_sized(gpu: &SharedGpu, size: u32, initial_layers: u32) -> Result<Self, VulkanError> {
        Self::new_with_format(gpu, size, initial_layers, Self::FORMAT)
    }

    /// Crea un array con formato explícito. Los formatos de bloque (`BC7_FORMAT`,
    /// `BC5_FORMAT`) solo admiten la subida completa de la cadena de mips: no se
    /// pueden blitear para generarlos en GPU.
    pub fn new_with_format(
        gpu: &SharedGpu,
        size: u32,
        initial_layers: u32,
        format: vk::Format,
    ) -> Result<Self, VulkanError> {
        let started = std::time::Instant::now();
        // La capacidad inicial es también el tope de capas de la imagen y de los
        // descriptores: nunca puede quedar en 0 ni por encima del máximo del shader.
        let initial_layers = initial_layers.clamp(1, Self::MAX_LAYERS);
        let (extent, mip_levels) = array_geometry_for(size, format);
        let image = gpu.create_image_layers(
            extent,
            initial_layers,
            mip_levels,
            format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        let created = started.elapsed();

        let mut array = Self {
            image,
            width: size,
            height: size,
            max_layers: initial_layers,
            next_layer: 0,
            max_source_dim: u32::MAX,
            format,
            staged: None,
            staged_uploaded: HashSet::new(),
            staged_bound_layers: 0,
            retired: Vec::new(),
        };
        let fill_started = std::time::Instant::now();
        array.reset(gpu)?;
        log::debug!(
            "[TextureArray] nuevo array {size}×{size} ({initial_layers} capas, {mip_levels} mips): \
             imagen {:.1} ms, capa 0 {:.1} ms",
            created.as_secs_f64() * 1000.0,
            fill_started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(array)
    }

    fn is_bc7(&self) -> bool {
        self.format == Self::BC7_FORMAT
    }

    /// Formato de bloque del array (`None` si es RGBA). Fija qué cadenas del
    /// `.raiasset` se pueden subir tal cual.
    fn block_format(&self) -> Option<TextureFormat> {
        block_format_for(self.format)
    }

    fn is_compressed(&self) -> bool {
        self.block_format().is_some()
    }

    pub fn fallback_layer() -> TextureLayer {
        0
    }

    /// Fija el tope de resolución de origen del tier global. Las capas ya
    /// empaquetadas conservan su contenido; se aplica a los siguientes
    /// `pack`/`pack_prepared_mips`/`reupload_layer`.
    pub fn set_max_source_dim(&mut self, max_source_dim: u32) {
        self.max_source_dim = max_source_dim.max(1);
    }

    pub fn max_source_dim(&self) -> u32 {
        self.max_source_dim
    }

    /// Lado actual (potencia de 2) del array (el de la imagen de trabajo).
    pub fn side(&self) -> u32 {
        self.width
    }

    /// Imagen que leen los descriptores. Mientras hay un cambio de lado
    /// pendiente es la del tier anterior, no la que recibe el repack.
    pub fn image(&self) -> &GpuImage {
        &self.image
    }

    /// Capas empaquetadas de la imagen de trabajo: los números de capa válidos
    /// para re-subir en el sitio son `1..packed_layers`.
    pub fn packed_layers(&self) -> u32 {
        self.next_layer
    }

    /// Imagen que reciben las subidas: la del lado nuevo si hay un cambio
    /// pendiente.
    fn work_image(&self) -> &GpuImage {
        self.staged.as_ref().unwrap_or(&self.image)
    }

    fn work_mips(&self) -> u32 {
        self.staged
            .as_ref()
            .map_or(self.image.mips, |image| image.mips)
    }

    /// Espera a la GPU antes de que una subida one-shot escriba en la imagen de
    /// trabajo cuando esa imagen es la enlazada a los descriptores.
    ///
    /// Con `staged` presente, `work_image()` es la imagen nueva del cambio de
    /// lado y ningún frame la muestrea todavía: escribirla no necesita espera.
    /// Sin `staged`, la subida modifica la imagen que los frames ya enviados
    /// pueden estar muestreando; la barrera del command buffer one-shot no
    /// sincroniza con esos submits anteriores, así que hay que drenar la GPU.
    fn wait_before_work_image_write(&self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        if self.staged.is_some() {
            return Ok(());
        }
        unsafe { gpu.device().device_wait_idle() }.map_err(|error| {
            crate::engine3d::vulkan::error::vk_error(
                "esperar la GPU antes de escribir el array de texturas",
                error,
            )
        })
    }

    /// `true` mientras haya una imagen nueva pendiente de enlazar: las
    /// subidas van a `staged` y los descriptores siguen leyendo la imagen
    /// anterior (sus capas aún no re-subidas están sin definir).
    pub fn has_staged_image(&self) -> bool {
        self.staged.is_some()
    }

    /// Marca una capa como subida al `staged` (si hay cambio de lado pendiente).
    fn mark_staged_uploaded(&mut self, layer: TextureLayer) {
        if self.staged.is_some() {
            self.staged_uploaded.insert(layer);
        }
    }

    /// Enlaza la imagen nueva y jubila la anterior. Solo debe llamarse cuando el
    /// repack ha subido las capas del tier: antes, las que él rellena están sin
    /// definir y se verían como basura. Las capas vivas que el job no cubre
    /// (texturas embebidas del glTF) se dejan en blanco aquí, igual que hacía
    /// `resize_side` al recrear la imagen; las que ya no referencia nadie no se
    /// tocan (`live` son las capas que el render puede muestrear).
    pub fn activate_staged(
        &mut self,
        gpu: &SharedGpu,
        live: &HashSet<TextureLayer>,
    ) -> Result<bool, VulkanError> {
        let Some(staged) = self.staged.take() else {
            return Ok(false);
        };
        let pending = staged_layers_to_fill(self.next_layer, &self.staged_uploaded, live);
        if !pending.is_empty() {
            let fill_started = std::time::Instant::now();
            let chain = white_block_chain(self.block_format(), self.width, staged.mips);
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            // Una subida para todas las capas pendientes: un staging y un submit
            // en vez de uno con su espera por capa.
            if let Err(error) = gpu.upload_block_mips_layers(&staged, &pending, &regions) {
                // Sin relleno no se puede enlazar: se restaura el cambio
                // pendiente para reintentar en el próximo frame.
                self.staged = Some(staged);
                return Err(error);
            }
            log::debug!(
                "[TextureArray] {} capas sin repack quedaron en blanco al enlazar ({:.1} ms, 1 \
                 submit): texturas que el job del tier no re-sube",
                pending.len(),
                fill_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        let retired = std::mem::replace(&mut self.image, staged);
        self.retired.push((retired, RETIRED_FRAMES));
        self.staged_uploaded.clear();
        log::debug!(
            "[TextureArray] lado {} enlazado tras el repack ({} capas)",
            self.width,
            self.next_layer
        );
        Ok(true)
    }

    /// Envejece las imágenes ya sustituidas y libera las que ninguna cola en
    /// vuelo puede estar leyendo.
    pub fn tick_retired(&mut self) {
        for (_, frames) in &mut self.retired {
            *frames = frames.saturating_sub(1);
        }
        self.retired.retain(|(_, frames)| *frames > 0);
    }

    /// Recrea la imagen con otro lado conservando capas e índices.
    ///
    /// En RGBA la imagen nueva se rellena con un blit de cada capa y sus mips,
    /// y sustituye a la anterior en el acto: el contenido es el mismo reescalado.
    ///
    /// En un array comprimido (BC7/BC5) no hay blit posible. La imagen nueva
    /// queda en `staged` y la anterior **sigue enlazada** hasta que el repack
    /// del tier termine: las capas 1..N las rellena él, así que pintarlas de
    /// blanco antes es trabajo tirado (decenas de MiB y un submit con espera
    /// por capa). Solo se rellena la capa 0, que es el fallback.
    ///
    /// Las páginas del atlas de splats se reescalan con el resto de la imagen:
    /// su rejilla es fija (16×16 tiles por capa) y el tile absorbe el cambio de
    /// lado (`worldgen::types::splat_tile_px`), así que no hay que remapear
    /// tiles ni índices.
    ///
    /// Devuelve `true` si la imagen de trabajo cambió: el llamador invalida las
    /// resoluciones efectivas de las capas de bloques para que el repack las
    /// vuelva a subir.
    pub fn resize_side(&mut self, gpu: &SharedGpu, side: u32) -> Result<bool, VulkanError> {
        let side = side.clamp(4, MODEL_TEXTURE_SIZE);
        if side == self.width {
            return Ok(false);
        }
        let old_side = self.width;
        let packed = self.next_layer;
        let started = std::time::Instant::now();
        let (extent, mip_levels) = array_geometry_for(side, self.format);
        let new_image = gpu.create_image_layers(
            extent,
            self.max_layers,
            mip_levels,
            self.format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        let created = started.elapsed();
        if self.is_compressed() {
            let fill_started = std::time::Instant::now();
            let chain = white_block_chain(self.block_format(), side, mip_levels);
            let white_bytes: usize = chain.iter().map(|(_, _, blocks)| blocks.len()).sum();
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            let layers: Vec<TextureLayer> = resize_prefilled_layers(packed).collect();
            gpu.upload_block_mips_layers(&new_image, &layers, &regions)?;
            // Si ya había una imagen nueva a medias se descarta: sus capas se
            // vuelven a subir porque el llamador invalida las resoluciones.
            if self.staged.is_none() {
                self.staged_bound_layers = packed;
            }
            // Un ciclo de tiers puede volver al lado que ya está enlazado: en ese
            // caso las capas de la imagen vieja siguen siendo válidas y se copian
            // tal cual antes de que el repack re-escriba las suyas. Sin esto,
            // `activate_staged` pintaría de blanco contenido bueno.
            let copied = new_image.extent == self.image.extent
                && self.staged_bound_layers > 0
                && mip_levels <= self.image.mips;
            if copied {
                gpu.copy_image_layers(
                    &self.image,
                    &new_image,
                    self.staged_bound_layers,
                    mip_levels,
                )?;
            }
            self.staged_uploaded.clear();
            if copied {
                self.staged_uploaded.extend(1..self.staged_bound_layers);
                log::debug!(
                    "[TextureArray] lado {side} recreado con el mismo extent: {} capas \
                     copiadas de la imagen enlazada",
                    self.staged_bound_layers
                );
            }
            if let Some(previous) = self.staged.replace(new_image) {
                drop(previous);
            }
            log::debug!(
                "[TextureArray] trabajo: lado {old_side} → {side} ({packed} capas, BC): imagen \
                 {:.1} ms, capa 0 blanca {:.1} ms ({:.1} MiB); {} capas sin rellenar (sigue \
                 enlazada la de {} hasta que el repack termine)",
                created.as_secs_f64() * 1000.0,
                fill_started.elapsed().as_secs_f64() * 1000.0,
                white_bytes as f64 / (1024.0 * 1024.0),
                packed.saturating_sub(1),
                self.image.extent.width
            );
        } else {
            // Todos los blits y todas las cadenas de mips en un único command
            // buffer: un submit y una espera para el array entero. Antes eran dos
            // submits con su espera por capa (120 para 60 capas) en el hilo del
            // motor, justo cuando se aplica el tier.
            let pairs: Vec<(TextureLayer, TextureLayer)> = resize_layer_pairs(packed).collect();
            let batch_started = std::time::Instant::now();
            gpu.blit_layers_and_mips(&self.image, &new_image, &pairs)?;
            let batch = batch_started.elapsed();
            let old = std::mem::replace(&mut self.image, new_image);
            drop(old);
            log::debug!(
                "[TextureArray] lado {old_side} → {side} ({packed} capas, RGBA): imagen {:.1} ms, \
                 blits+mips en 1 submit {:.1} ms",
                created.as_secs_f64() * 1000.0,
                batch.as_secs_f64() * 1000.0
            );
        }
        self.width = side;
        self.height = side;
        Ok(true)
    }

    pub fn reset(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        // Un reset de escena descarta el cambio de lado a medias: no hay capas
        // que conservar y el repack pendiente ya no aplica.
        self.staged = None;
        self.staged_uploaded.clear();
        self.staged_bound_layers = 0;
        self.retired.clear();
        self.width = self.image.extent.width;
        self.height = self.image.extent.height;
        // La capa 0 queda reservada al fallback blanco: `pack*` reparte desde la 1.
        // Si empezara en 0, la primera textura pisaría el fallback y `pack` devolvería
        // `fallback_layer()`, perdiendo la capa (nunca se cachea y `reupload_chain` la
        // rechaza).
        self.next_layer = 1;
        if self.is_compressed() {
            // El fallback de un array de bloques se rellena con los bloques ya
            // codificados: `upload_layer` comprimiría un RGBA 4K en CPU y eso
            // costaba segundos al crear el array de modelos en Ultra.
            // `reset` escribe en la capa 0 de la imagen enlazada: espera antes.
            self.wait_before_work_image_write(gpu)?;
            let chain = white_block_chain(self.block_format(), self.width, self.image.mips);
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(&self.image, 0, &regions)?;
        } else {
            // El fallback debe tener el lado de ESTE array: `upload_layer` sube el buffer
            // con `self.width`/`self.height`, y un blanco de 1024 en un array 4K dejaría
            // la capa 0 a medias.
            self.upload_layer(gpu, &solid_white_rgba(self.width), 0)?;
        }
        Ok(())
    }

    pub fn pack(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<TextureLayer, VulkanError> {
        // Tope del tier global antes de inflar al lado del array.
        let (rgba, w, h) = clamp_rgba_to_max_source_dim(rgba.to_vec(), w, h, self.max_source_dim);
        // Solo el mip 0 se genera en CPU; el resto lo produce la GPU con blits.
        let base = resize_rgba_vec_to_layer(rgba, w, h, self.width, self.height);
        self.upload_layer_from_mips(gpu, &[base])
    }

    /// Sube mips RGBA ya preparados en CPU (p. ej. hilo de precarga de modelos).
    /// Se conserva el mip 0 y se regenera la cadena en GPU.
    pub fn pack_prepared_mips(
        &mut self,
        gpu: &SharedGpu,
        mips: &[Vec<u8>],
    ) -> Result<TextureLayer, VulkanError> {
        if !layer_mip_chain_valid_for_array(mips) {
            log::error!(
                "[TextureArray] mip chain inválida ({} niveles) — reconstruyendo desde mip0",
                mips.len()
            );
        }
        self.pack_prepared_chain(gpu, TextureChainSource::Rgba(mips))
    }

    /// Sube una cadena de textura (RGBA o BC7 ya codificada).
    ///
    /// El camino codificado lleva los bloques del asset tal cual: solo se usa si
    /// el array es BC7 y la cadena cubre su lado. En cualquier otro caso se
    /// decodifica el mip que pide el tier y se sigue el camino RGBA (decode →
    /// resize → encode), que es el único que puede escalar.
    pub fn pack_prepared_chain(
        &mut self,
        gpu: &SharedGpu,
        source: TextureChainSource<'_>,
    ) -> Result<TextureLayer, VulkanError> {
        if let Some(layer) = self.upload_encoded_chain(gpu, source)? {
            return Ok(layer);
        }
        let base = self.base_layer_rgba(source);
        self.upload_layer_from_mips(gpu, &[base])
    }

    /// Re-sube una capa existente desde su origen RGBA (cambio de tier en
    /// caliente). Conserva el índice de capa para no invalidar `tex_idx`.
    pub fn reupload_layer(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<(), VulkanError> {
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        let (rgba, w, h) = clamp_rgba_to_max_source_dim(rgba.to_vec(), w, h, self.max_source_dim);
        let base = resize_rgba_vec_to_layer(rgba, w, h, self.width, self.height);
        // Subida del mip y cadena de mips en un solo submit (antes eran dos y
        // el repack del tier esperaba dos veces por textura).
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_rgba_mips_and_chain(
            self.work_image(),
            layer,
            &[(self.width, self.height, &base)],
        )?;
        self.mark_staged_uploaded(layer);
        Ok(())
    }

    /// Re-sube una cadena de mips completa en una capa existente eligiendo el
    /// mip que marca el tope actual (cambio de tier en caliente, sin mover la
    /// capa de array ni invalidar `tex_idx`).
    pub fn reupload_chain(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        mips: &[Vec<u8>],
    ) -> Result<(), VulkanError> {
        self.reupload_chain_source(gpu, layer, TextureChainSource::Rgba(mips))
    }

    /// Como `reupload_chain`, admitiendo una cadena ya codificada. En un array
    /// BC7 se suben los bloques del mip que coincide con el array, sin
    /// re-comprimir: es el mismo criterio que `pack_prepared_chain`.
    pub fn reupload_chain_source(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        source: TextureChainSource<'_>,
    ) -> Result<(), VulkanError> {
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        if let TextureChainSource::Encoded(chain) = source
            && let Some(regions) = self.encoded_regions(chain)
        {
            self.wait_before_work_image_write(gpu)?;
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
            self.mark_staged_uploaded(layer);
            return Ok(());
        }
        let base = self.base_layer_rgba(source);
        self.upload_layer(gpu, &base, layer)
    }

    /// Copia un tile RGBA en una capa ya empaquetada (mip 0). El shader de
    /// terreno lee el splat en LOD 0, así que no hace falta regenerar mips.
    pub fn blit_layer_tile(
        &self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        x: u32,
        y: u32,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<(), VulkanError> {
        if self.is_compressed() {
            return Err(VulkanError::new(
                "blit_layer_tile necesita un array RGBA (los comprimidos no admiten tiles)"
                    .to_string(),
            ));
        }
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        if w == 0 || h == 0 || x.saturating_add(w) > self.width || y.saturating_add(h) > self.height
        {
            return Err(VulkanError::new(format!(
                "tile {w}×{h} en ({x},{y}) fuera de {}×{}",
                self.width, self.height
            )));
        }
        if !tile_data_fits(rgba.len(), w, h) {
            return Err(VulkanError::new(format!(
                "datos RGBA insuficientes para el tile {w}×{h} ({} bytes)",
                rgba.len()
            )));
        }
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_rgba_layer_region(self.work_image(), 0, layer, x, y, w, h, rgba)
    }

    fn upload_layer_from_mips(
        &mut self,
        gpu: &SharedGpu,
        mips: &[Vec<u8>],
    ) -> Result<TextureLayer, VulkanError> {
        let Some(layer) = self.allocate_layer(gpu)? else {
            return Ok(Self::fallback_layer());
        };
        self.wait_before_work_image_write(gpu)?;
        if self.is_compressed() {
            // Los formatos de bloque no admiten blits de mips: la cadena se genera
            // en CPU y se sube entera, terminando en 4×4 (ver `array_geometry_for`).
            let encoded = self.encode_chain_for_array(mips);
            let regions: Vec<(u32, u32, &[u8])> = encoded
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        } else {
            let regions: Vec<_> = mips
                .iter()
                .enumerate()
                .map(|(level, data)| {
                    (
                        (self.width >> level).max(1),
                        (self.height >> level).max(1),
                        data.as_slice(),
                    )
                })
                .collect();
            gpu.upload_rgba_mips_and_chain(self.work_image(), layer, &regions)?;
        }
        self.next_layer += 1;
        self.mark_staged_uploaded(layer);
        Ok(layer)
    }

    /// Reserva la siguiente capa libre, ampliando el array si hace falta.
    /// `None` si el array está al tope: el llamador usa la capa de fallback.
    fn allocate_layer(&mut self, gpu: &SharedGpu) -> Result<Option<TextureLayer>, VulkanError> {
        while self.next_layer >= self.max_layers {
            if self.max_layers >= Self::MAX_LAYERS {
                log::error!(
                    "[TextureArray] array lleno ({} capas) — usando fallback",
                    self.max_layers
                );
                return Ok(None);
            }
            self.ensure_capacity(gpu)?;
        }
        Ok(Some(self.next_layer))
    }

    /// Sube la cadena codificada a una capa nueva si el array y el lado encajan.
    /// `None` cuando no aplica y hay que ir por el camino RGBA.
    fn upload_encoded_chain(
        &mut self,
        gpu: &SharedGpu,
        source: TextureChainSource<'_>,
    ) -> Result<Option<TextureLayer>, VulkanError> {
        let TextureChainSource::Encoded(chain) = source else {
            return Ok(None);
        };
        let Some(regions) = self.encoded_regions(chain) else {
            return Ok(None);
        };
        let Some(layer) = self.allocate_layer(gpu)? else {
            return Ok(Some(Self::fallback_layer()));
        };
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        self.next_layer += 1;
        self.mark_staged_uploaded(layer);
        Ok(Some(layer))
    }

    /// Regiones `(lado, lado, bloques)` de la cadena codificada que encajan en
    /// este array: el mip cuyo lado coincide con el array y los siguientes hasta
    /// 4×4. `None` si el array es RGBA, el formato de la cadena no coincide con
    /// el del array o la cadena es más pequeña que el array (los bloques no se
    /// pueden escalar).
    fn encoded_regions<'a>(&self, chain: &'a EncodedMipChain) -> Option<Vec<(u32, u32, &'a [u8])>> {
        if self.block_format() != Some(chain.format) {
            return None;
        }
        let (start, levels) =
            encoded_window_for_array(chain.side, chain.levels(), self.width, self.work_mips())?;
        block_regions_for_window(chain, start, levels, self.width)
    }

    /// Mip base en RGBA a la resolución del array. Con una cadena codificada
    /// solo se decodifica el nivel que pide el tier, nunca la textura entera.
    fn base_layer_rgba(&self, source: TextureChainSource<'_>) -> Vec<u8> {
        match source {
            TextureChainSource::Rgba(mips) => {
                // El tier global elige el mip más grande que no supere el tope;
                // el array fija el lado final. Así el 512/1024 del tier se aplica
                // también a las texturas horneadas, que ya traen su cadena.
                let selected = select_mip_for_cap(mips, self.max_source_dim)
                    .cloned()
                    .unwrap_or_else(|| vec![255, 255, 255, 255]);
                let (w, h) = infer_base_dimensions_from_mip0(&selected);
                resize_rgba_vec_to_layer(selected, w, h, self.width, self.height)
            }
            TextureChainSource::Encoded(chain) => {
                let Some((level, side)) = encoded_sample_level(chain, self.max_source_dim) else {
                    log::error!(
                        "[TextureArray] cadena codificada {:?} sin decodificador — se usa blanco",
                        chain.format
                    );
                    return vec![255; (self.width * self.height * 4) as usize];
                };
                let rgba = decode_block_level(chain.format, &chain.mips[level], side);
                resize_rgba_vec_to_layer(rgba, side, side, self.width, self.height)
            }
        }
    }

    /// Genera la cadena de mips desde `mips[0]` y la comprime al formato de bloque
    /// del array (BC7 o BC5).
    fn encode_chain_for_array(&self, mips: &[Vec<u8>]) -> Vec<(u32, u32, Vec<u8>)> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        let base = mips
            .first()
            .filter(|mip| mip.len() >= expected)
            .cloned()
            .unwrap_or_else(|| vec![255u8; expected]);
        let chain = generate_mip_chain_owned(base, self.width, self.height);
        let levels = self.work_mips() as usize;
        let bc7_settings = intel_tex_2::bc7::alpha_basic_settings();
        let mut encoded = Vec::with_capacity(levels);
        let mut side = self.width;
        for mip in chain.iter().take(levels) {
            let dimension = side.max(4);
            let blocks = if self.is_bc7() {
                let surface = intel_tex_2::RgbaSurface {
                    data: mip,
                    width: dimension,
                    height: dimension,
                    stride: dimension * 4,
                };
                intel_tex_2::bc7::compress_blocks(&bc7_settings, &surface)
            } else {
                // BC5: dos canales (x/y). Mismo tamaño de bloque que BC7.
                crate::engine3d::assets::bcn::encode_bc5_level(mip, dimension, dimension)
            };
            encoded.push((dimension, dimension, blocks));
            side = (side / 2).max(4);
        }
        encoded
    }

    /// Capas empaquetadas de la imagen que leen los descriptores.
    fn bound_packed_layers(&self) -> u32 {
        if self.staged.is_some() {
            self.staged_bound_layers
        } else {
            self.next_layer
        }
    }

    /// Duplica la capacidad conservando todas las capas ya empaquetadas.
    /// La copia es 1:1 (capa `i` → capa `i`), así que los `tex_idx` del ECS siguen vigentes.
    fn ensure_capacity(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        let new_capacity = next_capacity(self.max_layers);
        let started = std::time::Instant::now();

        // Sin `device_wait_idle`: `copy_image_layers` envía su copia a la misma
        // cola (en orden) y espera su fence, así que todo el trabajo anterior ya
        // terminó cuando la imagen vieja se destruye.

        // La imagen enlazada también crece: los `tex_idx` ya en uso apuntan a sus
        // capas y no pueden quedar fuera del rango que ve el shader.
        let bound_packed = self.bound_packed_layers();
        let bound_mips = self.image.mips;
        let new_bound = gpu.create_image_layers(
            self.image.extent,
            new_capacity,
            bound_mips,
            self.format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        gpu.copy_image_layers(&self.image, &new_bound, bound_packed, bound_mips)?;
        let old = std::mem::replace(&mut self.image, new_bound);
        drop(old);

        // La de trabajo (cambio de lado pendiente) crece igual y conserva lo que
        // el repack ya le haya subido.
        if let Some(staged) = self.staged.take() {
            let new_staged = gpu.create_image_layers(
                staged.extent,
                new_capacity,
                staged.mips,
                self.format,
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC,
                vk::ImageAspectFlags::COLOR,
                "texture-array",
            )?;
            gpu.copy_image_layers(&staged, &new_staged, self.next_layer, staged.mips)?;
            self.staged = Some(new_staged);
        }

        self.max_layers = new_capacity;
        log::debug!(
            "[TextureArray] array ampliado a {new_capacity} capas ({bound_packed} enlazadas, \
             {} de trabajo) en {:.1} ms",
            self.next_layer,
            started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(())
    }

    fn upload_layer(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        layer: TextureLayer,
    ) -> Result<(), VulkanError> {
        self.wait_before_work_image_write(gpu)?;
        if self.is_compressed() {
            let encoded = self.encode_chain_for_array(&[rgba.to_vec()]);
            let regions: Vec<(u32, u32, &[u8])> = encoded
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        } else {
            // El pixel blanco del fallback también genera sus mips en GPU, en el
            // mismo submit que la subida.
            gpu.upload_rgba_mips_and_chain(
                self.work_image(),
                layer,
                &[(self.width, self.height, rgba)],
            )?;
        }
        self.mark_staged_uploaded(layer);
        Ok(())
    }
}

/// Cadena de mips para el bake/precarga. Cada nivel se reduce exactamente a la
/// mitad con un promedio 2×2 (`downsample_2x`), no con el remuestreador general.
pub(crate) fn generate_mip_chain_owned(base: Vec<u8>, base_w: u32, base_h: u32) -> Vec<Vec<u8>> {
    let level_count = mip_level_count(base_w.max(base_h)) as usize;
    let mut chain = Vec::with_capacity(level_count);
    let mut cw = base_w;
    let mut ch = base_h;
    let mut current = base;
    for _ in 0..level_count {
        if cw <= 1 && ch <= 1 {
            chain.push(current);
            break;
        }
        let nw = (cw / 2).max(1);
        let nh = (ch / 2).max(1);
        // El nivel siguiente se calcula desde el actual y se guarda el actual sin
        // clonarlo (antes se clonaba cada nivel entero solo para conservarlo).
        let next = downsample_2x(&current, cw, ch, nw, nh);
        chain.push(current);
        current = next;
        cw = nw;
        ch = nh;
    }
    chain
}

/// Reduce a la mitad con promedio 2×2: cuatro lecturas y tres sumas por canal.
/// Es el filtro correcto cuando el factor es exactamente 2 (mipmaps); el
/// remuestreador general de `imageops` (pesos en coma flotante + ventana de
/// soporte) solo hace falta para cambios de tamaño arbitrarios.
///
/// Los lados impares o de 1 píxel replican el último texel, igual que
/// `pad_to_blocks` al comprimir. Como `resize_rgba_vec_to_layer`, no corrige
/// gamma: los bytes se promedian tal cual.
fn downsample_2x(rgba: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    if w == 0 || h == 0 || nw == 0 || nh == 0 || rgba.len() < (w * h * 4) as usize {
        out.fill(255);
        return out;
    }
    let stride = (w * 4) as usize;
    let last_x = (w as usize - 1) * 4;
    let last_y = h as usize - 1;
    for y in 0..nh as usize {
        let y0 = (y * 2).min(last_y) * stride;
        let y1 = (y * 2 + 1).min(last_y) * stride;
        let row0 = &rgba[y0..y0 + stride];
        let row1 = &rgba[y1..y1 + stride];
        for x in 0..nw as usize {
            let x0 = (x * 2 * 4).min(last_x);
            let x1 = (x * 2 * 4 + 4).min(last_x);
            let dst = (y * nw as usize + x) * 4;
            for c in 0..4 {
                let sum = u32::from(row0[x0 + c])
                    + u32::from(row0[x1 + c])
                    + u32::from(row1[x0 + c])
                    + u32::from(row1[x1 + c]);
                out[dst + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    out
}

/// Valida una cadena de mips cuadrada de cualquier lado (≤ `MODEL_TEXTURE_SIZE`)
/// y devuelve el lado de la base.
pub fn layer_mip_chain_base_side(mips: &[Vec<u8>]) -> Option<u32> {
    let mip0 = mips.first()?;
    let pixels = mip0.len() / 4;
    if pixels == 0 {
        return None;
    }
    let side = (pixels as f64).sqrt().round() as u32;
    if side == 0
        || (side as usize) * (side as usize) != pixels
        || side > MODEL_TEXTURE_SIZE
        || mips.len() != mip_level_count(side) as usize
    {
        return None;
    }
    let mut current = side;
    for mip in mips {
        if mip.len() != (current as usize) * (current as usize) * 4 {
            return None;
        }
        current = (current / 2).max(1);
    }
    Some(side)
}

pub fn layer_mip_chain_valid_for_array(mips: &[Vec<u8>]) -> bool {
    layer_mip_chain_base_side(mips).is_some()
}

/// Reduce un RGBA para que su lado mayor no supere `max_dim` (aspecto intacto).
pub fn clamp_rgba_to_max_source_dim(
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    max_dim: u32,
) -> (Vec<u8>, u32, u32) {
    let max_dim = max_dim.max(1);
    let longest = w.max(h);
    if longest <= max_dim || w == 0 || h == 0 {
        return (rgba, w, h);
    }
    let scale = max_dim as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let out = image::RgbaImage::from_raw(w, h, rgba)
        .map(|img| {
            image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle).into_raw()
        })
        .unwrap_or_else(|| vec![255; (nw as usize * nh as usize * 4).max(4)]);
    (out, nw, nh)
}

/// Mip más grande cuya resolución no supera `cap`; el último si todos la superan.
fn select_mip_for_cap(mips: &[Vec<u8>], cap: u32) -> Option<&Vec<u8>> {
    let mut fallback = None;
    for mip in mips {
        let (w, h) = infer_base_dimensions_from_mip0(mip);
        fallback = Some(mip);
        if w.max(h) <= cap.max(1) {
            return Some(mip);
        }
    }
    fallback
}

fn infer_base_dimensions_from_mip0(mip0: &[u8]) -> (u32, u32) {
    let pixels = (mip0.len() / 4).max(1) as u32;
    let side = (pixels as f64).sqrt().round() as u32;
    if side * side * 4 == mip0.len() as u32 {
        (side, side)
    } else {
        (1, 1)
    }
}

fn mip_level_count(size: u32) -> u32 {
    (u32::BITS - size.leading_zeros()).max(1)
}

/// Formato de bloque del `.raiasset` que corresponde a un `VkFormat` de array.
/// `None` si el array es RGBA8 (sin compresión).
pub fn block_format_for(format: vk::Format) -> Option<TextureFormat> {
    match format {
        TextureArray::BC7_FORMAT => Some(TextureFormat::Bc7Unorm),
        TextureArray::BC5_FORMAT => Some(TextureFormat::Bc5Unorm),
        _ => None,
    }
}

/// Niveles de mip de un array de bloques de lado `side`: la cadena se corta en
/// 4×4 (por debajo no hay bloque completo y los comprimidos no se pueden blitear
/// para generarlos). Es la ventana que `encoded_window_for_array` espera de una
/// cadena codificada.
pub fn block_array_mip_levels(side: u32) -> u32 {
    mip_level_count(side).saturating_sub(2).max(1)
}

/// Geometría pura (sin GPU) de un array cuadrado: extent y niveles de mip.
/// La usa `new_sized` para crear la imagen y los tests para comprobar el tamaño.
/// Extent y niveles de mip. En un formato de bloque (BC7/BC5) la cadena se corta
/// en 4×4: por debajo no hay bloque completo y los formatos comprimidos no se
/// pueden blitear para generarlos.
fn array_geometry_for(size: u32, format: vk::Format) -> (vk::Extent2D, u32) {
    let levels = if block_format_for(format).is_some() {
        block_array_mip_levels(size)
    } else {
        mip_level_count(size)
    };
    (
        vk::Extent2D {
            width: size,
            height: size,
        },
        levels,
    )
}

/// Bloque BC7 blanco (4×4). Los bloques son independientes, así que se repite
/// para rellenar una capa entera.
fn solid_white_bc7_block() -> Vec<u8> {
    let rgba = [255u8; 4 * 4 * 4];
    let surface = intel_tex_2::RgbaSurface {
        data: &rgba,
        width: 4,
        height: 4,
        stride: 4 * 4,
    };
    intel_tex_2::bc7::compress_blocks(&intel_tex_2::bc7::alpha_basic_settings(), &surface)
}

/// Bloque 4×4 de relleno del formato de bloque indicado. En BC5 no hay blanco
/// útil (255,255 da z=0): se usa el normal plano canónico lineal (128,128,255)
/// para que la capa de fallback del array de normales sea un normal válido.
fn solid_white_block(format: Option<TextureFormat>) -> Vec<u8> {
    match format {
        Some(TextureFormat::Bc5Unorm) => crate::engine3d::assets::bcn::encode_bc5_level(
            &[128, 128, 255, 255].repeat(4 * 4),
            4,
            4,
        ),
        _ => solid_white_bc7_block(),
    }
}

/// Cadena de mips blanca (bloques del formato del array) para rellenar una capa.
fn white_block_chain(
    format: Option<TextureFormat>,
    side: u32,
    levels: u32,
) -> Vec<(u32, u32, Vec<u8>)> {
    let block = solid_white_block(format);
    let mut chain = Vec::with_capacity(levels as usize);
    let mut side = side;
    for _ in 0..levels {
        let dimension = side.max(4);
        let blocks = (dimension / 4) as usize * (dimension / 4) as usize;
        chain.push((dimension, dimension, block.repeat(blocks)));
        side = (side / 2).max(4);
    }
    chain
}

/// Siguiente capacidad del array (potencias de 2, tope duro `MAX_LAYERS`).
/// Duplica siempre: el array 4K arranca en 4 capas y saltar directo a 256
/// reservaría ~20 GiB de VRAM.
fn next_capacity(current: u32) -> u32 {
    let next = current.saturating_mul(2).max(2);
    next.min(TextureArray::MAX_LAYERS)
}

/// Capas que sobreviven a un `resize_side`: todas las empaquetadas, copiadas
/// 1:1. Fija el contrato de que `tex_idx`/`tex_layers` y el atlas de splats
/// siguen apuntando a la misma capa después del cambio de lado.
fn resize_layer_pairs(packed_layers: u32) -> impl Iterator<Item = (u32, u32)> {
    (0..packed_layers).map(|layer| (layer, layer))
}

/// Capas de un array comprimido que se rellenan al recrear la imagen con otro
/// lado: solo la 0, que es el fallback blanco. Las demás las sube el repack del
/// tier sobre la imagen nueva mientras la anterior sigue enlazada; pintarlas de
/// blanco antes era trabajo tirado (una cadena de 21 MiB por capa en 4K, con su
/// submit y espera).
fn resize_prefilled_layers(_packed_layers: u32) -> std::ops::Range<u32> {
    0..1
}

/// Capas de la imagen nueva que el repack no tocó y que hay que dejar en blanco
/// al enlazarla: son texturas vivas que el job del tier no re-sube (las
/// embebidas del glTF, que no tienen clave `{modelo}::matN`). La 0 ya es el
/// fallback y las capas que no referencia nadie no se pintan.
fn staged_layers_to_fill(
    next_layer: u32,
    uploaded: &HashSet<TextureLayer>,
    live: &HashSet<TextureLayer>,
) -> Vec<TextureLayer> {
    (1..next_layer)
        .filter(|layer| !uploaded.contains(layer) && live.contains(layer))
        .collect()
}

/// `true` si `rgba_len` cubre los `w×h` texels RGBA que copia un tile, sin
/// desbordar el producto en dimensiones patológicas.
fn tile_data_fits(rgba_len: usize, w: u32, h: u32) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    let Some(needed) = (w as usize)
        .checked_mul(h as usize)
        .and_then(|texels| texels.checked_mul(4))
    else {
        return false;
    };
    rgba_len >= needed
}

fn resize_rgba_vec_to_layer(rgba: Vec<u8>, w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let expected = (tw * th * 4) as usize;
    if w == tw && h == th && rgba.len() == expected {
        return rgba;
    }
    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
        let resized = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle);
        return resized.into_raw();
    }
    vec![255; expected]
}

/// Resize a la resolución de origen (cuadrada, hasta `MODEL_TEXTURE_SIZE`) + mips.
/// Conserva 2K/4K para que el tier global pueda elegir el mip al subir a GPU.
pub fn build_layer_mip_chain_timed(rgba: Vec<u8>, w: u32, h: u32) -> LayerMipChain {
    let started = std::time::Instant::now();
    let side = w.max(h).clamp(1, MODEL_TEXTURE_SIZE);
    let base = resize_rgba_vec_to_layer(rgba, w, h, side, side);
    let mips = generate_mip_chain_owned(base, side, side);
    log::debug!(
        "[Textura] cadena de mips {side}×{side} ({} niveles) en {} ms",
        mips.len(),
        started.elapsed().as_millis()
    );
    LayerMipChain { mips, side }
}

/// Mip con lado ≤ 256 (o el último) para estimar el albedo medio sin recorrer 4K.
pub fn albedo_sample_mip(mips: &[Vec<u8>]) -> Option<&[u8]> {
    mips.iter()
        .find(|mip| (mip.len() / 4) <= 256 * 256)
        .or_else(|| mips.last())
        .map(Vec::as_slice)
}

/// Albedo medio (lineal aproximado) del mip de muestra de una cadena.
/// Con una cadena codificada se decodifica solo ese nivel (≤ 256²), no la textura.
pub fn chain_albedo_linear(source: TextureChainSource<'_>) -> Option<[f32; 3]> {
    match source {
        TextureChainSource::Rgba(mips) => albedo_sample_mip(mips).map(rgba_mip0_average_linear),
        TextureChainSource::Encoded(chain) => {
            let (level, side) = encoded_sample_level(chain, 256)?;
            let rgba = decode_block_level(chain.format, chain.mips.get(level)?, side);
            Some(rgba_mip0_average_linear(&rgba))
        }
    }
}

/// Ventana de mips de una cadena codificada que encaja en un array de lado
/// `array_side`: `(nivel inicial, niveles a subir)`.
///
/// Ambos lados son potencias de dos, así que el nivel que se convierte en mip 0
/// del array es `log2(chain_side / array_side)` y se suben los `array_mips`
/// niveles siguientes (hasta 4×4). `None` si la cadena es más pequeña que el
/// array (BC7 no se puede escalar) o no llega a 4×4.
pub fn encoded_window_for_array(
    chain_side: u32,
    chain_levels: u32,
    array_side: u32,
    array_mips: u32,
) -> Option<(usize, u32)> {
    if !chain_side.is_power_of_two() || !array_side.is_power_of_two() {
        return None;
    }
    if chain_side < array_side || chain_side < 4 || array_side < 4 {
        return None;
    }
    let start = (chain_side / array_side).trailing_zeros() as usize;
    let levels = array_mips.max(1) as usize;
    if start + levels > chain_levels as usize {
        return None;
    }
    Some((start, levels as u32))
}

/// Regiones que espera `SharedGpu::upload_block_mips` desde el nivel `start` de la
/// cadena: `(lado, lado, bloques)` bajando de lado en lado hasta 4×4. `None` si
/// algún nivel no tiene los bloques que le corresponden. Vale para BC7 y BC5: los
/// dos usan bloques 4×4 de 16 B.
fn block_regions_for_window(
    chain: &EncodedMipChain,
    start: usize,
    levels: u32,
    array_side: u32,
) -> Option<Vec<(u32, u32, &[u8])>> {
    let mut regions = Vec::with_capacity(levels as usize);
    let mut side = array_side.max(4);
    for level in start..start + levels as usize {
        let blocks = chain.mips.get(level)?;
        let row_blocks = (side as usize) / 4;
        let needed = row_blocks * row_blocks * 16;
        if blocks.len() < needed {
            return None;
        }
        regions.push((side, side, &blocks[..needed]));
        side = (side / 2).max(4);
    }
    Some(regions)
}

/// Nivel de la cadena codificada que corresponde al tope del tier: el mip más
/// grande cuyo lado no supere `cap` (el último si todos lo superan). Devuelve
/// `(nivel, lado)`. `None` en formatos que este módulo no sabe decodificar.
fn encoded_sample_level(chain: &EncodedMipChain, cap: u32) -> Option<(usize, u32)> {
    if !matches!(
        chain.format,
        TextureFormat::Bc7Unorm | TextureFormat::Bc5Unorm
    ) || chain.mips.is_empty()
    {
        return None;
    }
    let cap = cap.max(1);
    let mut side = chain.side.max(1);
    let mut chosen = (0usize, side);
    for level in 0..chain.mips.len() {
        chosen = (level, side);
        if side <= cap || side == 1 {
            break;
        }
        side = (side / 2).max(1);
    }
    Some(chosen)
}

/// Decodifica un nivel comprimido a RGBA8 cuadrado. Solo lo usan los caminos de
/// fallback: array RGBA o cadena de otro formato/tamaño que el del array. BC5
/// reconstruye la `z` lineal igual que el shader (`normal_z_byte`).
fn decode_block_level(format: TextureFormat, blocks: &[u8], side: u32) -> Vec<u8> {
    if format == TextureFormat::Bc5Unorm {
        return crate::engine3d::assets::bcn::decode_bc5(blocks, side, side);
    }
    let side = side.max(1);
    let side_usize = side as usize;
    let blocks_per_row = side_usize.div_ceil(4);
    let mut out = vec![0u8; side_usize * side_usize * 4];
    let mut block = [0u8; 4 * 4 * 4];
    for by in 0..blocks_per_row {
        for bx in 0..blocks_per_row {
            let start = (by * blocks_per_row + bx) * 16;
            let Some(compressed) = blocks.get(start..start + 16) else {
                continue;
            };
            bcdec_rs::bc7(compressed, &mut block, 4 * 4);
            for y in 0..4usize {
                let ty = by * 4 + y;
                if ty >= side_usize {
                    break;
                }
                for x in 0..4usize {
                    let tx = bx * 4 + x;
                    if tx >= side_usize {
                        break;
                    }
                    let src = (y * 4 + x) * 4;
                    let dst = (ty * side_usize + tx) * 4;
                    out[dst..dst + 4].copy_from_slice(&block[src..src + 4]);
                }
            }
        }
    }
    out
}

fn solid_white_rgba(size: u32) -> Vec<u8> {
    resize_rgba_vec_to_layer(vec![255, 255, 255, 255], 1, 1, size, size)
}

/// Promedio RGB mip0 (sRGB bytes → linear aproximado).
pub fn rgba_mip0_average_linear(mip0: &[u8]) -> [f32; 3] {
    if mip0.len() < 4 {
        return [1.0, 1.0, 1.0];
    }
    let px = mip0.len() / 4;
    if px == 0 {
        return [1.0, 1.0, 1.0];
    }
    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    for i in 0..px {
        let o = i * 4;
        r += mip0[o] as u64;
        g += mip0[o + 1] as u64;
        b += mip0[o + 2] as u64;
    }
    let n = px as f64;
    [
        (r as f64 / n / 255.0) as f32,
        (g as f64 / n / 255.0) as f32,
        (b as f64 / n / 255.0) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_capacity_doubles_until_hard_cap() {
        assert_eq!(next_capacity(TextureArray::INITIAL_LAYERS), 64);
        assert_eq!(next_capacity(64), 128);
        assert_eq!(next_capacity(128), TextureArray::MAX_LAYERS);
        // Array 4K: nunca salta de 4 directo a 256 (≈20 GiB de VRAM).
        assert_eq!(next_capacity(4), 8);
        assert_eq!(next_capacity(8), 16);
        assert_eq!(next_capacity(16), 32);
    }

    #[test]
    fn layer_mip_chain_accepts_any_power_of_two_side() {
        for side in [64u32, 512, 1024, 2048, MODEL_TEXTURE_SIZE] {
            let mips = generate_mip_chain_owned(solid_white_rgba(side), side, side);
            assert_eq!(layer_mip_chain_base_side(&mips), Some(side));
            assert!(layer_mip_chain_valid_for_array(&mips));
        }
    }

    #[test]
    fn downsample_2x_averages_each_2x2_block() {
        // Damero 4×4: cada bloque 2×2 mezcla dos 0 y dos 255 → 127,5 redondeado.
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4u32 {
            for x in 0..4u32 {
                let value = if (x + y) % 2 == 0 { 0u8 } else { 255u8 };
                rgba.extend_from_slice(&[value, value / 2, value.saturating_add(1), 200]);
            }
        }
        let out = downsample_2x(&rgba, 4, 4, 2, 2);
        assert_eq!(out.len(), 2 * 2 * 4);
        for px in out.as_chunks::<4>().0 {
            assert_eq!(px[0], 128, "256/2 redondeado");
            assert_eq!(px[1], 64);
            assert_eq!(px[2], 128);
            // El alfa no se toca: 200 en las cuatro muestras.
            assert_eq!(px[3], 200);
        }
    }

    #[test]
    fn downsample_2x_replicates_edges_on_odd_sides() {
        // 3×1 → 2×1: la columna derecha repite el último texel (no inventa negro).
        let rgba = [10u8, 0, 0, 255, 20, 0, 0, 255, 40, 0, 0, 255];
        let out = downsample_2x(&rgba, 3, 1, 2, 1);
        assert_eq!(out, vec![15, 0, 0, 255, 40, 0, 0, 255]);
    }

    #[test]
    fn mip_chain_sides_halve_down_to_one() {
        let mips = generate_mip_chain_owned(vec![128u8; 16 * 16 * 4], 16, 16);
        let sides: Vec<u32> = mips
            .iter()
            .map(|mip| ((mip.len() / 4) as f64).sqrt() as u32)
            .collect();
        assert_eq!(sides, vec![16, 8, 4, 2, 1]);
        // 4×1: `mip_level_count` usa el lado mayor y la altura se queda en 1.
        let mips = generate_mip_chain_owned(vec![128u8; 4 * 4], 4, 1);
        let lens: Vec<usize> = mips.iter().map(Vec::len).collect();
        assert_eq!(lens, vec![16, 8, 4]);
    }

    #[test]
    fn layer_mip_chain_rejects_incomplete_chains() {
        let mut mips = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
        assert_eq!(layer_mip_chain_base_side(&mips), Some(256));
        mips.pop();
        assert_eq!(layer_mip_chain_base_side(&mips), None);
        // Mip intermedio con tamaño incorrecto.
        let mut broken = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
        broken[2].push(0);
        assert_eq!(layer_mip_chain_base_side(&broken), None);
    }

    #[test]
    fn build_layer_mip_chain_preserves_native_side_up_to_4k() {
        let chain = build_layer_mip_chain_timed(vec![255u8; 2048 * 2048 * 4], 2048, 2048);
        assert_eq!(chain.side, 2048);
        assert_eq!(chain.mips[0].len(), 2048 * 2048 * 4);
        // Una fuente pequeña no se infla.
        let small = build_layer_mip_chain_timed(vec![255u8; 64 * 64 * 4], 64, 64);
        assert_eq!(small.side, 64);
    }

    #[test]
    fn albedo_sample_mip_avoids_walking_the_full_4k_mip() {
        let mips = generate_mip_chain_owned(solid_white_rgba(4096), 4096, 4096);
        let sample = albedo_sample_mip(&mips).expect("mip para albedo");
        let pixels = sample.len() / 4;
        let side = (pixels as f64).sqrt() as u32;
        assert!(side <= 256, "lado {side} > 256");
    }

    #[test]
    fn next_capacity_never_exceeds_max_layers() {
        assert_eq!(
            next_capacity(TextureArray::MAX_LAYERS),
            TextureArray::MAX_LAYERS
        );
        assert_eq!(next_capacity(256), 256);
        assert_eq!(next_capacity(300), TextureArray::MAX_LAYERS);
    }

    #[test]
    fn array_side_follows_tier_cap() {
        assert_eq!(array_side_for_cap(512), 512);
        assert_eq!(array_side_for_cap(1024), 1024);
        assert_eq!(array_side_for_cap(2048), 2048);
        assert_eq!(array_side_for_cap(4096), 4096);
        assert_eq!(array_side_for_cap(10_000), MODEL_TEXTURE_SIZE);
        assert_eq!(array_side_for_cap(1), 4);
    }

    #[test]
    fn bc7_geometry_stops_at_four_pixels() {
        let (_, rgba_mips) = array_geometry_for(512, TextureArray::FORMAT);
        let (_, bc7_mips) = array_geometry_for(512, TextureArray::BC7_FORMAT);
        assert_eq!(rgba_mips, 10);
        assert_eq!(bc7_mips, 8);
        // 512 … 4 → el último mip es un bloque completo.
        let chain = white_block_chain(Some(TextureFormat::Bc7Unorm), 512, bc7_mips);
        assert_eq!(chain.len(), 8);
        assert_eq!(chain[0].0, 512);
        assert_eq!(chain.last().expect("último").0, 4);
        assert_eq!(chain[0].2.len(), (512 / 4) * (512 / 4) * 16);
    }

    #[test]
    fn bc5_geometry_and_blocks_match_bc7() {
        // BC5 usa el mismo bloque 4×4 de 16 B que BC7: la geometría del array y
        // las regiones de subida son idénticas.
        let (extent_bc7, bc7_mips) = array_geometry_for(2048, TextureArray::BC7_FORMAT);
        let (extent_bc5, bc5_mips) = array_geometry_for(2048, TextureArray::BC5_FORMAT);
        assert_eq!((extent_bc5.width, extent_bc5.height), (2048, 2048));
        assert_eq!((extent_bc7.width, extent_bc7.height), (2048, 2048));
        assert_eq!(bc5_mips, bc7_mips);
        assert_eq!(
            block_format_for(TextureArray::BC5_FORMAT),
            Some(TextureFormat::Bc5Unorm)
        );
        assert_eq!(
            block_format_for(TextureArray::BC7_FORMAT),
            Some(TextureFormat::Bc7Unorm)
        );
        assert_eq!(block_format_for(TextureArray::FORMAT), None);

        let chain = white_block_chain(Some(TextureFormat::Bc5Unorm), 512, 8);
        assert_eq!(chain[0].2.len(), TextureFormat::Bc5Unorm.mip_len(512, 512));
        assert_eq!(chain.last().expect("último").2.len(), 16);
    }

    #[test]
    fn normal_maps_go_to_the_bc5_array_only_above_the_standard_side() {
        use MaterialArrayTarget::{Model, Normal, Standard};
        // Tier Low (tope 512): todo al array estándar RGBA, sin crear el de normales.
        assert_eq!(
            material_array_target(MaterialTextureKind::Normal, 2048, 512),
            Standard
        );
        // Tier alto: el normal hi-res se separa en BC5 y el resto sigue en modelos.
        assert_eq!(
            material_array_target(MaterialTextureKind::Normal, 2048, 4096),
            Normal
        );
        assert_eq!(
            material_array_target(MaterialTextureKind::Color, 2048, 4096),
            Model
        );
        // Una fuente de 1K nunca abandona el array estándar.
        assert_eq!(
            material_array_target(MaterialTextureKind::Color, 1024, 4096),
            Standard
        );
        assert_eq!(
            material_array_target(MaterialTextureKind::Normal, 1024, 4096),
            Standard
        );
    }

    #[test]
    fn tier_repack_decision_follows_the_effective_layer_side() {
        // Tier que baja: la capa subida a 2048 no sirve para un tope de 1024.
        assert!(needs_tier_repack(Some(2048), Some(2048), 1024));
        assert!(!needs_tier_repack(Some(2048), Some(1024), 1024));
        // Tier que sube con un asset que solo trae 512: nada que re-subir.
        assert!(!needs_tier_repack(Some(512), Some(512), 4096));
        // Capa de array de bloques invalidada por el reescalado (2K → 4K).
        assert!(needs_tier_repack(Some(2048), None, 4096));
        // Textura que nunca llegó a subirse.
        assert!(needs_tier_repack(None, None, 1024));
        assert!(needs_tier_repack(None, Some(512), 1024));
        // Origen que ya cabe en el tier: no hay nada que re-subir.
        assert!(!needs_tier_repack(Some(1024), Some(1024), 4096));
    }

    #[test]
    fn a_layer_lowered_to_the_standard_array_records_the_tier_side() {
        // El array estándar sigue al tier (`standard_array_side_for_cap`): con
        // Low mide 512, no 1024. Registrar `min(origen, TEXTURE_SIZE)` dejaba la
        // capa marcada como incompleta para siempre y el repack la volvía a
        // bajar en cada cambio de tier.
        let (source, cap) = (2048u32, 512u32);
        let desired = source.min(cap);
        assert_eq!(desired, 512);
        assert!(!needs_tier_repack(Some(source), Some(desired), cap));
        // El valor que se registraba antes sí se consideraba pendiente.
        assert!(needs_tier_repack(
            Some(source),
            Some(source.min(TextureArray::TEXTURE_SIZE)),
            cap
        ));
    }

    #[test]
    fn new_sized_model_array_geometry_is_4k_with_13_mips() {
        let (extent, mips) = array_geometry_for(MODEL_TEXTURE_SIZE, TextureArray::FORMAT);
        assert_eq!(MODEL_TEXTURE_SIZE, 4096);
        assert_eq!(extent.width, 4096);
        assert_eq!(extent.height, 4096);
        assert_eq!(mips, 13);
    }

    #[test]
    fn reset_white_pixel_uses_the_array_size() {
        let white = solid_white_rgba(MODEL_TEXTURE_SIZE);
        assert_eq!(
            white.len(),
            (MODEL_TEXTURE_SIZE * MODEL_TEXTURE_SIZE * 4) as usize
        );
        assert!(white.iter().all(|&b| b == 255));

        // El array por defecto sigue generando un blanco de 1024².
        let white = solid_white_rgba(TextureArray::TEXTURE_SIZE);
        assert_eq!(
            white.len(),
            (TextureArray::TEXTURE_SIZE * TextureArray::TEXTURE_SIZE * 4) as usize
        );
        assert!(white.iter().all(|&b| b == 255));
    }

    #[test]
    fn hi_res_layer_tag_is_inverse_and_unique() {
        let legacy_layer = 1u32;
        let tagged = tag_hi_res_layer(legacy_layer);
        assert_eq!(untag_layer(tagged), legacy_layer);
        assert_eq!(untag_layer(legacy_layer), legacy_layer);
        assert!(tagged & HI_RES_LAYER_TAG != 0);
        assert_eq!(legacy_layer & HI_RES_LAYER_TAG, 0);
        // Una capa 4K etiquetada nunca compara igual que una legacy con el mismo
        // número de capa real: los dos arrays empiezan a contar en 0.
        assert_ne!(tagged, legacy_layer);
        assert_ne!(tagged, 0);
        assert!(
            untag_layer(tagged) < TextureArray::MAX_LAYERS,
            "la capa desenmascarada debe seguir siendo un índice Vulkan válido"
        );
        // El array intermedio usa otro bit: la misma capa real en los dos arrays
        // no colisiona, y `untag_layer` limpia las dos marcas.
        let mid = tag_mid_res_layer(legacy_layer);
        assert_ne!(mid, tagged);
        assert_ne!(mid, legacy_layer);
        assert_eq!(untag_layer(mid), legacy_layer);
        assert_eq!(layer_block_array_slot(tagged), Some(BlockArraySlot::Main));
        assert_eq!(layer_block_array_slot(mid), Some(BlockArraySlot::Mid));
        assert_eq!(layer_block_array_slot(legacy_layer), None);
    }

    #[test]
    fn every_block_array_has_its_own_layer_namespace() {
        use super::{MaterialTextureKind, tag_block_layer};
        // Un mismo número de capa en los cuatro arrays de bloques debe dar
        // cuatro valores distintos: `swap_texture_layer` recambia por valor y no
        // puede distinguir el array de destino.
        let layer = 7u32;
        let arrays = [
            (MaterialTextureKind::Color, BlockArraySlot::Main),
            (MaterialTextureKind::Color, BlockArraySlot::Mid),
            (MaterialTextureKind::Normal, BlockArraySlot::Main),
            (MaterialTextureKind::Normal, BlockArraySlot::Mid),
        ];
        let tags: Vec<u32> = arrays
            .iter()
            .map(|&(kind, slot)| tag_block_layer(kind, slot, layer))
            .collect();
        for (index, &tag) in tags.iter().enumerate() {
            assert_eq!(untag_layer(tag), layer, "la capa real se recupera intacta");
            assert_eq!(
                layer_block_array_slot(tag),
                Some(arrays[index].1),
                "el slot se lee de la marca"
            );
            for (other_index, &other) in tags.iter().enumerate() {
                if index != other_index {
                    assert_ne!(
                        tag, other,
                        "{:?} y {:?} no pueden compartir valor de capa",
                        arrays[index], arrays[other_index]
                    );
                }
            }
        }
    }

    #[test]
    fn a_layer_is_only_reuploadable_while_it_is_packed() {
        // Capa 3 de un array con 4 capas empaquetadas: se puede re-subir.
        assert!(layer_is_packed(tag_hi_res_layer(3), 4));
        assert!(layer_is_packed(tag_mid_res_layer(3), 4));
        // El array se recreó con menos capas empaquetadas: la capa 3 ya no está.
        assert!(!layer_is_packed(tag_hi_res_layer(3), 2));
        assert!(!layer_is_packed(tag_mid_res_layer(3), 2));
        // El límite es exclusivo y la capa 0 (fallback) nunca se re-sube.
        assert!(layer_is_packed(tag_hi_res_layer(2), 3));
        assert!(!layer_is_packed(tag_hi_res_layer(3), 3));
        assert!(!layer_is_packed(tag_hi_res_layer(0), 4));
        // Una capa legacy del array estándar no tiene marca de array de bloques.
        assert!(!layer_is_packed(3, 4));
    }

    #[test]
    fn swapping_a_layer_only_touches_its_own_array() {
        use super::{MaterialTextureKind, tag_block_layer};
        // Mismo recambio por valor que `swap_texture_layer` sobre las claves del
        // caché: la capa 3 del array de modelos no debe arrastrar a la capa 3 del
        // array de normales (el fallo que dejaba `::normal` apuntando a una capa
        // fuera de las empaquetadas del array BC5).
        let model_main = tag_block_layer(MaterialTextureKind::Color, BlockArraySlot::Main, 3);
        let normal_main = tag_block_layer(MaterialTextureKind::Normal, BlockArraySlot::Main, 3);
        let mut layers = std::collections::HashMap::from([
            ("model::mat0".to_string(), model_main),
            ("model::mat1".to_string(), model_main),
            ("model::mat0::normal".to_string(), normal_main),
        ]);
        let replacement = tag_block_layer(MaterialTextureKind::Color, BlockArraySlot::Mid, 9);
        for value in layers.values_mut() {
            if *value == model_main {
                *value = replacement;
            }
        }
        assert_eq!(layers["model::mat0"], replacement);
        assert_eq!(layers["model::mat1"], replacement);
        assert_eq!(
            layers["model::mat0::normal"], normal_main,
            "la capa del array de normales no se recambia"
        );
    }

    #[test]
    fn albedo_array_follows_the_layer_tags() {
        use super::{AlbedoArray, tag_hi_res_layer, tag_mid_res_layer};
        assert_eq!(AlbedoArray::from_layer(3), AlbedoArray::Standard);
        assert_eq!(
            AlbedoArray::from_layer(tag_hi_res_layer(3)),
            AlbedoArray::Main
        );
        assert_eq!(
            AlbedoArray::from_layer(tag_mid_res_layer(3)),
            AlbedoArray::Mid
        );
        assert!(!AlbedoArray::Standard.is_block());
        assert!(AlbedoArray::Main.is_block());
        assert!(AlbedoArray::Mid.is_block());
    }

    #[test]
    fn chain_routing_never_picks_an_array_bigger_than_the_chain() {
        // Ultra (array principal 4096): una cadena 2K va al intermedio, una 4K al
        // principal y una 1K al estándar.
        assert_eq!(
            block_array_slot_for_chain(2048, 4096),
            Some(BlockArraySlot::Mid)
        );
        assert_eq!(
            block_array_slot_for_chain(4096, 4096),
            Some(BlockArraySlot::Main)
        );
        assert_eq!(block_array_slot_for_chain(1024, 4096), None);
        // High (array 2048): la 2K cabe exacta en el principal y la 4K se sirve
        // de sus mips bajos (ventana), nunca del intermedio.
        assert_eq!(
            block_array_slot_for_chain(2048, 2048),
            Some(BlockArraySlot::Main)
        );
        assert_eq!(
            block_array_slot_for_chain(4096, 2048),
            Some(BlockArraySlot::Main)
        );
        // Medium (1024): el lado efectivo es 1K y se sirve del array estándar.
        assert_eq!(block_array_slot_for_chain(2048, 1024), None);
        // Lado sin array (entre 1025 y 2047) con tier 4K: mejor estándar que
        // escalar hacia arriba.
        assert_eq!(block_array_slot_for_chain(1500, 4096), None);
    }

    #[test]
    fn material_maps_share_the_mid_array_at_ultra_and_albedo_keeps_its_side() {
        use super::{BlockArraySlot, MaterialTextureRole};
        // Ultra: el albedo 4K va al principal y el 2K al intermedio.
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Albedo, 4096, 4096),
            Some(BlockArraySlot::Main)
        );
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Albedo, 2048, 4096),
            Some(BlockArraySlot::Mid)
        );
        // Los mapas comparten array (el set 4 es único por frame): una cadena 4K
        // se sirve de los mips 2K del intermedio, sin re-codificar.
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Map, 4096, 4096),
            Some(BlockArraySlot::Mid)
        );
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Map, 2048, 4096),
            Some(BlockArraySlot::Mid)
        );
        // High: el principal ya es 2K y no hace falta el intermedio.
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Map, 2048, 2048),
            Some(BlockArraySlot::Main)
        );
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Albedo, 4096, 2048),
            Some(BlockArraySlot::Main)
        );
        // Una textura de 1K sigue en el array estándar.
        assert_eq!(
            block_array_slot_for_texture(MaterialTextureRole::Map, 1024, 4096),
            None
        );
    }

    #[test]
    fn clamp_rgba_keeps_small_textures_untouched() {
        let rgba = vec![7u8; 64 * 32 * 4];
        let (out, w, h) = clamp_rgba_to_max_source_dim(rgba.clone(), 64, 32, 1024);
        assert_eq!((w, h), (64, 32));
        assert_eq!(out, rgba);
    }

    #[test]
    fn clamp_rgba_scales_the_longest_side_to_the_cap() {
        let rgba = vec![255u8; 2048 * 1024 * 4];
        let (out, w, h) = clamp_rgba_to_max_source_dim(rgba, 2048, 1024, 512);
        assert_eq!((w, h), (512, 256));
        assert_eq!(out.len(), (512 * 256 * 4) as usize);
    }

    #[test]
    fn select_mip_for_cap_picks_the_largest_mip_under_the_cap() {
        let mips = vec![
            vec![0u8; 1024 * 1024 * 4],
            vec![0u8; 512 * 512 * 4],
            vec![0u8; 256 * 256 * 4],
        ];
        assert_eq!(
            select_mip_for_cap(&mips, 2048).map(Vec::len),
            Some(1024 * 1024 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 1024).map(Vec::len),
            Some(1024 * 1024 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 512).map(Vec::len),
            Some(512 * 512 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 128).map(Vec::len),
            Some(256 * 256 * 4)
        );
    }

    /// Cadena BC7 de ceros con el tamaño de bloque correcto en cada nivel.
    fn encoded_chain(side: u32) -> EncodedMipChain {
        let mut mips = Vec::new();
        let mut current = side;
        for _ in 0..mip_level_count(side) {
            mips.push(vec![0u8; TextureFormat::Bc7Unorm.mip_len(current, current)]);
            current = (current / 2).max(1);
        }
        EncodedMipChain::new(side, TextureFormat::Bc7Unorm, mips).expect("cadena válida")
    }

    #[test]
    fn encoded_window_starts_at_the_mip_that_matches_the_array() {
        // Origen 2048 con array 512: se empieza en el mip 2 (512) y se suben los
        // 8 niveles que pediría la geometría BC7 del array.
        let (start, levels) = encoded_window_for_array(2048, 12, 512, 8).expect("ventana");
        assert_eq!(start, 2);
        assert_eq!(levels, 8);
        // Cadena y array del mismo lado: mip 0.
        assert_eq!(encoded_window_for_array(1024, 11, 1024, 9), Some((0, 9)));
        assert_eq!(encoded_window_for_array(4096, 13, 4096, 11), Some((0, 11)));
    }

    #[test]
    fn encoded_window_rejects_sources_smaller_than_the_array() {
        // BC7 no se puede escalar: 256 en un array 512 debe caer al camino RGBA.
        assert_eq!(encoded_window_for_array(256, 9, 512, 8), None);
        // El caso del congelón: una fuente 2K en el array 4K de Ultra no se puede
        // subir como bloques, y el camino anterior la recomprimía a 4K.
        assert_eq!(
            encoded_window_for_array(2048, 12, 4096, block_array_mip_levels(4096)),
            None
        );
        // Una cadena que no llega a 4×4 tampoco sirve.
        assert_eq!(encoded_window_for_array(2048, 5, 512, 8), None);
        // Lados no potencia de dos.
        assert_eq!(encoded_window_for_array(300, 9, 512, 8), None);
    }

    #[test]
    fn a_tier_switch_always_finds_a_block_window_without_encoding() {
        use super::{
            BlockArraySlot, MaterialTextureRole, array_side_for_cap, block_array_mip_levels,
            block_array_slot_for_texture, encoded_window_for_array, mip_level_count,
        };
        // Pares (lado de la cadena, tope del tier) que llegan al array de bloques:
        // una 2K en Ultra debe tener ventana en el intermedio sin re-codificar.
        for (chain_side, cap) in [(2048u32, 4096u32), (4096, 4096), (2048, 2048), (4096, 2048)] {
            let slot = block_array_slot_for_texture(MaterialTextureRole::Map, chain_side, cap)
                .expect("una cadena hi-res siempre tiene array");
            let array_side = match slot {
                BlockArraySlot::Main => array_side_for_cap(cap),
                BlockArraySlot::Mid => super::MID_TEXTURE_SIZE,
            };
            assert!(
                encoded_window_for_array(
                    chain_side,
                    mip_level_count(chain_side),
                    array_side,
                    block_array_mip_levels(array_side),
                )
                .is_some(),
                "cadena {chain_side} en array {array_side}: la ventana debe existir sin escalar"
            );
        }
    }

    #[test]
    fn encoded_window_regions_bottom_out_at_four_pixels() {
        let chain = encoded_chain(16);
        let (_, array_mips) = array_geometry_for(8, TextureArray::BC7_FORMAT);
        let (start, levels) =
            encoded_window_for_array(chain.side, chain.levels(), 8, array_mips).expect("ventana");
        assert_eq!((start, levels), (1, 2));
        let regions = block_regions_for_window(&chain, start, levels, 8).expect("regiones");
        assert_eq!(regions.len(), 2);
        assert_eq!((regions[0].0, regions[0].1), (8, 8));
        assert_eq!((regions[1].0, regions[1].1), (4, 4));
        // 8×8 son 2×2 bloques; 4×4 uno.
        assert_eq!(regions[0].2.len(), 4 * 16);
        assert_eq!(regions[1].2.len(), 16);
    }

    #[test]
    fn bc5_chain_regions_use_the_same_window_as_bc7() {
        // Una cadena BC5 de 2048 se sube tal cual a un array BC5 de 2048: 10 mips
        // (2048 … 4) de bloques de 16 B, sin decodificar a RGBA en ningún punto.
        let mut mips = Vec::new();
        let mut current = 2048u32;
        for _ in 0..mip_level_count(2048) {
            mips.push(vec![0u8; TextureFormat::Bc5Unorm.mip_len(current, current)]);
            current = (current / 2).max(1);
        }
        let chain =
            EncodedMipChain::new(2048, TextureFormat::Bc5Unorm, mips).expect("cadena válida");
        let (_, array_mips) = array_geometry_for(2048, TextureArray::BC5_FORMAT);
        let (start, levels) =
            encoded_window_for_array(chain.side, chain.levels(), 2048, array_mips)
                .expect("ventana");
        assert_eq!((start, levels), (0, 10));
        let regions = block_regions_for_window(&chain, start, levels, 2048).expect("regiones");
        assert_eq!((regions[0].0, regions[0].1), (2048, 2048));
        assert_eq!(
            regions[0].2.len(),
            TextureFormat::Bc5Unorm.mip_len(2048, 2048)
        );
        assert_eq!((regions.last().expect("último").0, 4), (4, 4));
    }

    #[test]
    fn decode_block_level_reads_bc5_as_rgba_with_reconstructed_z() {
        // Normal plano canónico lineal tal como lo guarda el pipeline.
        let flat = crate::engine3d::assets::bcn::encode_bc5_level(
            &[128, 128, 255, 255].repeat(4 * 4),
            4,
            4,
        );
        let rgba = decode_block_level(TextureFormat::Bc5Unorm, &flat, 4);
        assert_eq!(rgba.len(), 4 * 4 * 4);
        for px in rgba.as_chunks::<4>().0 {
            assert_eq!(px[3], 255, "alfa opaco");
            assert!(px[2] >= 250, "z del plano: {}", px[2]);
            assert_eq!(
                px[2],
                crate::engine3d::assets::bcn::normal_z_byte(px[0], px[1])
            );
        }
    }

    #[test]
    fn encoded_chain_validation_matches_block_sizes() {
        assert!(EncodedMipChain::is_valid(
            16,
            TextureFormat::Bc7Unorm,
            &encoded_chain(16).mips
        ));
        // Nivel con bytes de RGBA en vez de bloques.
        assert!(!EncodedMipChain::is_valid(
            16,
            TextureFormat::Bc7Unorm,
            &[vec![0u8; 16 * 16 * 4]]
        ));
        // Cadena incompleta (le falta el último nivel).
        let mut mips = encoded_chain(16).mips.to_vec();
        mips.pop();
        assert!(!EncodedMipChain::is_valid(
            16,
            TextureFormat::Bc7Unorm,
            &mips
        ));
    }

    #[test]
    fn encoded_sample_level_picks_the_tier_mip() {
        let chain = encoded_chain(2048);
        assert_eq!(encoded_sample_level(&chain, 512), Some((2, 512)));
        assert_eq!(encoded_sample_level(&chain, 256), Some((3, 256)));
        assert_eq!(encoded_sample_level(&chain, 4096), Some((0, 2048)));
        // Formato sin decodificador en este módulo.
        let rgba = EncodedMipChain {
            side: 16,
            format: TextureFormat::Rgba8UnormSrgb,
            mips: Arc::new(vec![vec![0u8; 16 * 16 * 4]]),
        };
        assert_eq!(encoded_sample_level(&rgba, 512), None);
    }

    #[test]
    fn default_new_keeps_1024_geometry() {
        // `new()` delega en `new_sized` con estos dos valores.
        assert_eq!(TextureArray::TEXTURE_SIZE, 1024);
        assert_eq!(TextureArray::INITIAL_LAYERS, 32);
        let (extent, mips) = array_geometry_for(TextureArray::TEXTURE_SIZE, TextureArray::FORMAT);
        assert_eq!(extent.width, 1024);
        assert_eq!(extent.height, 1024);
        assert_eq!(mips, 11);
    }

    #[test]
    fn standard_array_side_follows_the_tier_up_to_1024() {
        // Tier global: low 512 / medium 1024 / high 2048 / ultra 4096. El array
        // estándar solo guarda texturas de hasta 1024; por encima de eso el
        // enrutado manda la textura al array de modelos.
        assert_eq!(standard_array_side_for_cap(512), 512);
        assert_eq!(standard_array_side_for_cap(1024), 1024);
        assert_eq!(standard_array_side_for_cap(2048), 1024);
        assert_eq!(standard_array_side_for_cap(4096), 1024);
        assert_eq!(standard_array_side_for_cap(256), 256);
        // Nunca por debajo del mínimo de la geometría.
        assert_eq!(standard_array_side_for_cap(1), 4);
        // El lado es potencia de 2 y la geometría (mips) se recalcula con él.
        for cap in [512u32, 1024, 2048, 4096] {
            let side = standard_array_side_for_cap(cap);
            assert!(side.is_power_of_two());
            let (extent, mips) = array_geometry_for(side, TextureArray::FORMAT);
            assert_eq!(extent.width, side);
            assert_eq!(mips, mip_level_count(side));
        }
    }

    #[test]
    fn resize_side_keeps_every_packed_layer_at_the_same_index() {
        // `resize_side` copia capa `i` → capa `i`: `tex_idx`, `tex_layers` y las
        // páginas del atlas de splats siguen vigentes tras cambiar de tier.
        for packed in [1u32, 2, 7, TextureArray::INITIAL_LAYERS, 64] {
            let pairs: Vec<(u32, u32)> = resize_layer_pairs(packed).collect();
            assert_eq!(pairs.len(), packed as usize);
            assert!(
                pairs
                    .iter()
                    .enumerate()
                    .all(|(i, (from, to))| { *from == i as u32 && *to == i as u32 })
            );
        }
        assert_eq!(resize_layer_pairs(0).count(), 0);
    }

    #[test]
    fn resize_only_prefills_the_fallback_layer_of_a_compressed_array() {
        // Las capas 1..N de un array BC7/BC5 las rellena el repack del tier sobre
        // la imagen nueva; pintarlas de blanco en `resize_side` era trabajo
        // tirado (21 MiB por capa en 4K, con su submit y espera).
        assert_eq!(resize_prefilled_layers(0).collect::<Vec<_>>(), vec![0]);
        assert_eq!(resize_prefilled_layers(1).collect::<Vec<_>>(), vec![0]);
        assert_eq!(resize_prefilled_layers(12).collect::<Vec<_>>(), vec![0]);
        // La capa 0 sigue siendo un blanco válido: el bloque se repite, no se
        // comprime un RGBA 4K en CPU.
        let chain = white_block_chain(Some(TextureFormat::Bc7Unorm), 4096, 11);
        assert_eq!(chain.len(), 11);
        assert_eq!(chain[0].2.len(), 16 * 1024 * 1024);
        let block = &chain[0].2[..16];
        assert_eq!(chain[0].2, block.repeat(chain[0].2.len() / 16));
        assert_eq!(chain.last().expect("último mip").2.len(), 16);
    }

    #[test]
    fn staged_activation_fills_only_the_live_layers_the_repack_did_not_touch() {
        // Capas 1, 2 y 4 las subió el repack; la 3 es una textura embebida del
        // glTF que el job no cubre y se deja en blanco al enlazar (como antes).
        let uploaded: HashSet<TextureLayer> = [1, 2, 4].into_iter().collect();
        let live: HashSet<TextureLayer> = [1, 2, 3, 4].into_iter().collect();
        assert_eq!(staged_layers_to_fill(5, &uploaded, &live), vec![3]);
        // Sin capas pendientes no se toca nada.
        let all: HashSet<TextureLayer> = [1, 2, 3, 4].into_iter().collect();
        assert!(staged_layers_to_fill(5, &all, &live).is_empty());
        // La capa 0 (fallback) nunca entra en el repaso.
        assert!(staged_layers_to_fill(1, &HashSet::new(), &live).is_empty());
        // Una capa que el repack no subió pero ya no referencia nadie no se
        // pinta: el relleno solo protege lo que el shader puede muestrear.
        let live: HashSet<TextureLayer> = [1, 2, 4].into_iter().collect();
        assert!(staged_layers_to_fill(5, &uploaded, &live).is_empty());
    }

    #[test]
    fn a_new_tier_change_refills_every_live_layer_again() {
        // `resize_side` vacía `staged_uploaded` al recrear la imagen de trabajo:
        // el plan de relleno vuelve a cubrir todas las capas vivas y no se queda
        // con las del tier anterior ni deja capas sin rellenar si el tier cambia
        // dos veces seguidas (el relleno anterior ya no aplica a la imagen nueva).
        let live: HashSet<TextureLayer> = [1, 2, 3, 4, 5].into_iter().collect();
        let previous_tier: HashSet<TextureLayer> = [1, 2, 3].into_iter().collect();
        assert!(staged_layers_to_fill(4, &previous_tier, &live).is_empty());
        assert_eq!(
            staged_layers_to_fill(4, &HashSet::new(), &live),
            vec![1, 2, 3],
            "un cambio de tier nuevo vuelve a rellenar todas las capas vivas"
        );
        // Con más capas empaquetadas, el plan crece con ellas y sigue empezando
        // por la 1 (la 0 es el fallback).
        assert_eq!(
            staged_layers_to_fill(6, &HashSet::new(), &live),
            vec![1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn resize_batch_covers_every_packed_layer_and_no_capacity_slot() {
        // Solo se graban las capas empaquetadas del array enlazado, no las
        // reservadas por la capacidad: un array de 64 huecos con 5 capas hace 5
        // blits y 5 cadenas de mips, no 64.
        let max_layers = 64u32;
        let packed = 5u32;
        let pairs: Vec<(TextureLayer, TextureLayer)> = resize_layer_pairs(packed).collect();
        assert_eq!(pairs.len(), packed as usize);
        assert!(pairs.iter().all(|&(from, to)| from == to));
        assert!(
            pairs
                .iter()
                .all(|&(from, _)| from < packed && from < max_layers)
        );
    }

    #[test]
    fn tile_data_validation_rejects_short_and_overflowing_buffers() {
        assert!(tile_data_fits(4 * 4 * 4, 4, 4));
        assert!(tile_data_fits(4 * 4 * 4 + 1, 4, 4));
        assert!(!tile_data_fits(4 * 4 * 4 - 1, 4, 4));
        assert!(!tile_data_fits(0, 0, 0));
        // El producto en `usize` (y aun en `u64`) no debe desbordar ni aceptar
        // un buffer corto para dimensiones enormes.
        assert!(!tile_data_fits(usize::MAX, u32::MAX, u32::MAX));
    }
}
