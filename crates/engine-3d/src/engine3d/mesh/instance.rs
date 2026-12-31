use crate::engine3d::texture::untag_layer;

// ---------------------------------------------------------------------------
// Per-instance data for the instanced rendering pipeline
// ---------------------------------------------------------------------------

/// Ruta `texture_2d_array` del pipeline forward. PNG de UI en pantalla: solo
/// `screen_hud_image`.
#[allow(dead_code)]
pub const RENDER_KIND_HUD_OVERLAY: f32 = 3.0;

/// Terreno generado. El fragmento mezcla hierba, tierra, arcilla, arena, piedra
/// y nieve a partir de la capa base guardada en `tex_layer_pad.w`.
pub const RENDER_KIND_TERRAIN: f32 = 4.0;

/// Fantasma de colocación. Alpha uniforme (`flag_pad.y`), sin Fresnel de cristal
/// ni descartes por el alpha de la textura.
pub const RENDER_KIND_GHOST: f32 = 5.0;
/// Water surface: `forward.frag` animates its normal with `aura_color.w`.
pub const RENDER_KIND_WATER: f32 = 6.0;

/// Sentinel encoding "no material map" in `InstanceData::material_maps`.
/// It must stay strictly between the shader branches: `>= -0.5` means a
/// standard-array layer and `<= -1.5` a model-array layer (see
/// `has_material_map` in `shaders/raster/forward.frag`), so `-1.0` is neither.
pub const NO_MATERIAL_MAP: f32 = -1.0;

// ---------------------------------------------------------------------------
/// Data uploaded per draw instance to the GPU.
///
/// Layout (192 bytes):
///   offset   0..64  → model matrix, column-major (4 × vec4<f32>)
///   offset  64..80  → flag_pad  (x = selection flag, y = alpha, z = render_kind, w = roughness o -1)
///   offset  80..96  → tex_layer_pad  (x = capa albedo; y = metallic; z = probe index; w = ior/terrain base)
///   offset  96..112 → base_color_factor
///   offset 112..128 → emissive_factor (xyz emissive, w = normal_scale;
///                     0 se lee como 1.0 en el shader)
///   offset 128..144 → material_maps (x = MR layer, y = AO layer, z = emissive layer, w = normal layer)
///   offset 144..160 → alpha_params (x = alphaCutoff glTF, y = alphaMode 0/1/2, z = 1 derivative tangent frame, w = LOD cross-fade code)
///   offset 160..192  blend_ground, blend_splat (see `ground_blend.rs`)
///
/// Los material maps codifican array + capa en el MISMO float (ver
/// [`material_map_layer_f32`]): `-1` = sin mapa, `>= 0` = capa del array
/// estándar y `<= -2` = capa del array de modelos.
///
/// Coincide con las locations 4..15 de `InstanceInput` en `shaders/raster/forward.vert`.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model: [[f32; 4]; 4],
    pub flag_pad: [f32; 4], // x: selección/hover, y: alpha, z: render_kind, w: roughness (-1 = default)
    pub tex_layer_pad: [f32; 4], // x: capa albedo; y: metallic; z probe; w ior/terrain base
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 4], // xyz emissive, w = glTF normalTexture.scale
    pub material_maps: [f32; 4], // x: MR, y: AO, z: emissive, w: normal (ver `material_map_layer_f32`)
    /// x = glTF `alphaCutoff` (MASK), y = `alphaMode` (0 OPAQUE, 1 MASK, 2 BLEND).
    /// Sin este dato el shader descartaba todo texel con alfa < 0.98 en el pase
    /// opaco y las tarjetas de pelo MASK/BLEND desaparecían al colocar la
    /// entidad (el ghost, con descarte desactivado, las mostraba completas).
    pub alpha_params: [f32; 4],
    /// Ground blend: x ground height under the origin, yz slope, w blend height
    /// (0 = off).
    pub blend_ground: [f32; 4],
    /// x splat tile + 256 * atlas layer, yz chunk origin, w 1 / chunk side.
    pub blend_splat: [f32; 4],
}

/// Codifica una capa de material map para `InstanceData::material_maps`.
///
/// Los dos arrays (estándar y de modelos) numeran sus capas desde 0, así que la
/// capa sola no dice de dónde leer. `HI_RES_LAYER_TAG` no viaja en el float tal
/// cual: `2^31 + capa` no es representable en `f32` (a exponente 31 la mantisa
/// avanza de 256 en 256, y cualquier capa < 256 se redondearía a `2^31`). Por eso
/// el array se marca con el signo, que sí es exacto:
/// `capa` (>= 0) para el array estándar y `-(capa + 2)` para el de modelos, con
/// `-1` reservado a "sin mapa". `layer` debe ser una capa real, no el centinela
/// `u32::MAX`.
#[must_use]
pub fn material_map_layer_f32(layer: u32) -> f32 {
    if crate::engine3d::texture::layer_block_array_slot(layer).is_some() {
        -(crate::engine3d::texture::untag_layer(layer) as f32 + 2.0)
    } else {
        layer as f32
    }
}

/// Exact piecewise sRGB→linear curve of `srgb_to_linear` in `forward.frag`.
/// Figure colours travel as linear factors now, but they used to be sampled
/// from an 8-bit sRGB 1×1 albedo texture, so the same quantization and curve
/// keep the rendered colour unchanged.
#[must_use]
pub fn figure_srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear base colour of a flat-coloured figure (`BoxShapeSnapshot::color` or
/// `MergedSubmesh::color`), matching the old sRGB 1×1 texture bytes decoded by
/// `forward.frag`.
#[must_use]
pub fn figure_flat_base_color(color: [f32; 3]) -> [f32; 3] {
    color.map(|channel| {
        let byte = (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        figure_srgb_to_linear(byte as f32 / 255.0)
    })
}

/// Colour factor for a figure part/submesh: the flat linear colour when the
/// part samples the shared white layer (or its pending library fallback), or
/// white when it samples a real texture (which keeps its untinted look).
#[must_use]
pub fn figure_part_base_color(color: [f32; 4], flat: bool) -> [f32; 3] {
    if flat {
        figure_flat_base_color([color[0], color[1], color[2]])
    } else {
        [1.0, 1.0, 1.0]
    }
}

/// Sets the RGB factor of a flat-coloured instance; alpha stays untouched.
pub fn set_figure_flat_base_color(inst: &mut InstanceData, color: [f32; 3]) {
    let linear = figure_flat_base_color(color);
    inst.base_color_factor[0] = linear[0];
    inst.base_color_factor[1] = linear[1];
    inst.base_color_factor[2] = linear[2];
}

impl InstanceData {
    pub fn new(model: glam::Mat4, flag: f32, tex_layer: u32) -> Self {
        Self {
            model: model.to_cols_array_2d(),
            flag_pad: [flag, 1.0, 0.0, -1.0],
            // z = índice de reflection probe (-1 = sin probe → entorno procedural).
            // La capa puede venir marcada del array 4K: el shader recibe solo el
            // índice Vulkan real, dentro de la imagen enlazada en el set correcto.
            tex_layer_pad: [untag_layer(tex_layer) as f32, 0.0, -1.0, 0.0],
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            // w = normal_scale por defecto (las piezas de modelo lo sobrescriben).
            emissive_factor: [0.0, 0.0, 0.0, 1.0],
            material_maps: [NO_MATERIAL_MAP; 4],
            // OPAQUE con cutoff por defecto: el shader conserva el descarte
            // (<0.98 opaco / >=0.98 blend) hasta que la pieza fija modo.
            alpha_params: [0.5, 0.0, 0.0, 0.0],
            blend_ground: [0.0; 4],
            blend_splat: [0.0; 4],
        }
    }
}

/// Modos `alphaMode` glTF que viajan en `InstanceData::alpha_params[1]`.
pub const ALPHA_MODE_OPAQUE: u8 = 0;
pub const ALPHA_MODE_MASK: u8 = 1;
pub const ALPHA_MODE_BLEND: u8 = 2;

/// Alpha where `forward.frag` splits the opaque pass from the blend pass.
pub const OPAQUE_ALPHA_THRESHOLD: f32 = 0.98;
/// Lowest alpha a figure colour keeps, so glass never becomes fully invisible.
pub const MIN_GLASS_ALPHA: f32 = 0.10;
/// Roughness of a glass figure: glossy highlights and SSR/RT reflections
/// (no refraction; the shader's blend Fresnel handles grazing edges).
pub const GLASS_ROUGHNESS: f32 = 0.12;

/// Sanitized glass alpha of a figure (`BoxShapeSnapshot::color[3]`).
#[must_use]
pub fn figure_glass_alpha(alpha: f32) -> f32 {
    if alpha.is_finite() {
        alpha.clamp(MIN_GLASS_ALPHA, 1.0)
    } else {
        1.0
    }
}

/// Whether a figure colour alpha draws in the blend pass.
#[must_use]
pub fn figure_is_glass(alpha: f32) -> bool {
    alpha < OPAQUE_ALPHA_THRESHOLD
}

/// Pone el alphaMode/alphaCutoff glTF de una pieza en la instancia.
pub fn apply_alpha_params(inst: &mut InstanceData, alpha_mode: u8, alpha_cutoff: f32) {
    inst.alpha_params = [alpha_cutoff, alpha_mode as f32, 0.0, 0.0];
}

/// Misma disposición que `InstanceData` más la base de paleta por instancia
/// (offset 160, location 16): permite instanciar la misma pieza en varios
/// personajes con un solo draw, porque cada instancia lee SU paleta del SSBO
/// (`palette[joint_base[x] + joint]`). `prepare_uploads` parchea este campo
/// en los bytes ya empaquetados; en CPU queda a cero siempre.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinnedInstanceData {
    pub model: [[f32; 4]; 4],
    pub flag_pad: [f32; 4],
    pub tex_layer_pad: [f32; 4],
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 4],
    pub material_maps: [f32; 4],
    pub alpha_params: [f32; 4],
    /// Base (en matrices de 64 B) de la paleta de esta instancia en el SSBO
    /// de joints del frame. Solo `x` se usa; el resto viaja a cero.
    pub joint_base: [u32; 4],
}

impl SkinnedInstanceData {
    pub fn from_instance(inst: &InstanceData) -> Self {
        Self {
            model: inst.model,
            flag_pad: inst.flag_pad,
            tex_layer_pad: inst.tex_layer_pad,
            base_color_factor: inst.base_color_factor,
            emissive_factor: inst.emissive_factor,
            material_maps: inst.material_maps,
            alpha_params: inst.alpha_params,
            joint_base: [0; 4],
        }
    }
}
