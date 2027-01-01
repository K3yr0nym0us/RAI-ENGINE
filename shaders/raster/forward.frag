#version 450
// textureLod() con sampler de sombra (variante Level, sin derivados implícitos)
// requiere esta extensión en GLSL para Vulkan.
#extension GL_EXT_texture_shadow_lod : require

layout(location = 0) in vec3 v_world;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 3) in vec4 v_flag;
layout(location = 4) flat in vec4 v_tex;
layout(location = 5) in vec4 v_curr;
layout(location = 6) in vec4 v_prev;
layout(location = 7) flat in vec4 v_base_color_factor;
layout(location = 8) flat in vec4 v_emissive_factor;
layout(location = 9) flat in vec4 v_material_maps;
layout(location = 10) in vec4 v_tangent;
layout(location = 11) flat in vec4 v_alpha_params;
// Ground blend (see `ground_blend.rs`): x = splat tile + 256 * atlas layer,
// yz = world XZ of the chunk column, w = 1 / chunk side.
layout(location = 12) flat in vec4 v_blend_splat;
// x = height above the ground, y = blend height (0 = off), zw = ground slope.
layout(location = 13) in vec4 v_blend;

layout(set = 0, binding = 0) uniform Scene {
    mat4 view_proj;
    mat4 view_proj_stable;
    mat4 prev_view_proj;
    mat4 inv_view_proj;
    vec4 cam_pos;
    vec4 light_dir;
    vec4 light_color;
    mat4 light_view_proj;
    vec4 light_params;
    vec4 jitter;
    // x = near, y = far, z = reflejos, w = capa GPU de Grass.
    vec4 depth_plane;
    vec4 shadow_bias;
    vec4 aura_color; // rgb = color del aura de interacción
    mat4 cascade_view_proj[4];
    vec4 cascade_splits;
    vec4 cascade_extent;
    vec4 cascade_params;
} u;

layout(set = 0, binding = 1) uniform sampler2DArrayShadow shadow_map;

// Point lights from MaterialKind::Light particles: bounded active list chosen
// by relevance to the camera. Mirrors `particles/light.rs`:
// MAX_ACTIVE_POINT_LIGHTS = 8, MAX_SHADOWED_POINT_LIGHTS = 4.
const int MAX_POINT_LIGHTS = 8;
const int MAX_SHADOWED_LIGHTS = 4;
// Header: x = active count, y = 1 / shadow map size, z = near plane, w unused.
struct PointLight {
    vec4 position_range;   // xyz = visual light position, w = range
    vec4 color_intensity;  // rgb = linear color, w = intensity
    vec4 shadow_info;      // x = shadow slot (< 0 = no shadow)
    vec4 shadow_pos_near;  // xyz = stable shadow anchor, w = near plane
};
layout(set = 0, binding = 5) uniform PointLights {
    vec4 header;
    PointLight lights[MAX_POINT_LIGHTS];
} pl;
// 6 faces per shadowed light packed as 2D depth layers (`slot * 6 + face`).
layout(set = 0, binding = 6) uniform sampler2DArrayShadow point_shadow_maps;

// Sombras volumétricas: el humo/niebla se agrupa en una textura 3D de transmitancia,
// T = exp(-sigma * integral de densidad hacia el sol), calculada en el pase volumétrico.
// Una lectura por fragmento proyecta la sombra del medio sobre esta superficie.
layout(set = 0, binding = 2) uniform sampler3D volume_light;
layout(set = 0, binding = 3) uniform VolParams {
    vec4 center;        // xyz = centro del volumen (mundo)
    vec4 half_extent;   // xyz = semiextensión (m)
    vec4 resolution;
    vec4 light_dir;
    vec4 params;        // w = intensidad de la proyección sobre superficies
    vec4 history_center;
    vec4 history_meta;
} vol;

layout(set = 1, binding = 0) uniform sampler2DArray albedo_tex;
// Material maps: cada mapa (MR/AO/emissive/normal) se empaqueta en el array estándar,
// en el de modelos o en el de normales por separado, así que el albedo de una pieza
// puede vivir en uno y su normal en otro. Este set enlaza los tres arrays a la vez
// para que cada mapa elija con el signo de su componente (`v_material_maps`):
//   -1      → sin mapa
//   >= 0    → capa del array estándar (`albedo_tex`, set 1)
//   <= -2   → capa del lado de modelos: b1 para color, b2 para normales
layout(set = 4, binding = 0) uniform sampler2DArray map_std_tex;
layout(set = 4, binding = 1) uniform sampler2DArray map_model_tex;
// Normal maps hi-res: BC5 (solo x/y, sin variante sRGB). La z se reconstruye abajo.
layout(set = 4, binding = 2) uniform sampler2DArray map_normal_tex;
layout(set = 3, binding = 0) uniform highp samplerCubeArray probe_cube;
layout(push_constant) uniform Push {
    uint joint_base;
    float pass_kind;
} pc;

layout(location = 0) out vec4 out_color;
layout(location = 1) out vec4 out_normal_rough;
layout(location = 2) out vec4 out_albedo;
layout(location = 3) out vec4 out_world;
layout(location = 4) out vec2 out_velocity;

// Primera cascada cuyo split cubre la distancia al ojo; -1 (sin sombra) más allá
// del último split. `cascade_params.w` es el número de cascadas activo.
int shadow_cascade(float view_dist) {
    int count = int(clamp(u.cascade_params.w, 0.0, 4.0));
    int cascade = -1;
    for (int i = 0; i < count; i++) {
        if (view_dist <= u.cascade_splits[i]) {
            cascade = i;
            break;
        }
    }
    return cascade;
}

float shadow_pcf(vec3 world, vec3 n) {
    if (u.light_color.w < 0.5) {
        return 1.0;
    }
    float view_dist = distance(world, u.cam_pos.xyz);
    int cascade = shadow_cascade(view_dist);
    if (cascade < 0) {
        return 1.0;
    }
    vec3 ldir = normalize(u.light_dir.xyz);
    float ndotl = max(dot(normalize(n), ldir), 0.0);
    float slope_n = abs(dot(normalize(n), ldir));
    // El bias escala con el texel del shadow map, no es metros fijos: u.jitter.w
    // son metros/texel, así que se autoajusta al tier y a la cascada.
    float texel_m = max(u.jitter.w, 0.05);
    float normal_scale = u.shadow_bias.x + u.shadow_bias.y * (1.0 - ndotl)
        + texel_m * (1.5 + 2.0 * (1.0 - slope_n));
    vec3 biased = world + ldir * normal_scale;
    vec4 clip = u.cascade_view_proj[cascade] * vec4(biased, 1.0);
    vec3 ndc = clip.xyz / clip.w;
    vec2 uv = ndc.xy * 0.5 + 0.5;
    uv.y = 1.0 - uv.y;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 1.0;
    }
    float slope = sqrt(max(1.0 - ndotl * ndotl, 0.0));
    float depth_ref = ndc.z - (u.shadow_bias.z + u.shadow_bias.w * slope);
    // Un texel del mapa medido en metros de mundo: cascade_extent es semilado.
    float texel_world = 2.0 * max(u.cascade_extent[cascade], 0.001) * u.cascade_params.z;
    // cascade_params.x es el radio suave en metros; convertido a texeles solo
    // decide 3×3 vs 5×5 (umbral 2.5).
    float radius_texels = max(u.cascade_params.x, 0.0) / max(texel_world, 0.001);
    int reach = radius_texels > 2.5 ? 2 : 1;
    // Paso en UV = 1/lado del mapa. Los taps caen en CENTROS de texel (commit 4d85de2).
    float texel = u.cascade_params.z;
    float sum = 0.0;
    float used = 0.0;
    for (int y = -reach; y <= reach; y++) {
        for (int x = -reach; x <= reach; x++) {
            vec2 off = vec2(float(x), float(y)) * texel;
            // textureLod (variante Level) en vez de texture(): los early-return
            // de arriba crean control flow no uniforme y texture() usaria
            // derivados implicitos (UB). El shadow map no tiene mips.
            // sampler2DArrayShadow: .z = capa, .w = Dsub (NO al revés).
            sum += textureLod(shadow_map, vec4(uv + off, float(cascade), depth_ref), 0.0);
            used += 1.0;
        }
    }
    // Sin fundido en las costuras: mezclar hacia 1.0 (luz total) en el borde dejaba
    // un anillo brillante de ~fade_width metros que seguía a la cámara, porque los
    // cortes se miden desde el ojo. El salto de densidad entre capas no es visible
    // con el PCF centrado en texel, así que se muestrea la capa elegida tal cual.
    return sum / used;
}

// Smooth attenuation that reaches exactly zero at `range` (windowed inverse square).
float point_attenuation(float dist, float range) {
    if (range <= 1e-5 || dist >= range) {
        return 0.0;
    }
    float x = dist / range;
    float window = clamp(1.0 - x * x, 0.0, 1.0);
    window *= window;
    return window / (1.0 + dist * dist);
}

// Omnidirectional point shadow: selects one of the six faces by the dominant
// world axis of the light-to-fragment direction and samples a 2D depth layer.
// The face basis mirrors `particles/light.rs::cube_face_basis` exactly.
float point_shadow(vec3 world, vec3 n, vec3 shadow_pos, float range, float near_plane, int slot) {
    const float POINT_SHADOW_BIAS = 0.0015;
    const float POINT_SHADOW_NORMAL_BIAS = 0.03;
    float near = max(near_plane, 0.001);
    float far = max(range, near * 2.0);
    float texel = pl.header.y;
    vec3 rel = world - shadow_pos;
    float dist = length(rel);
    if (dist <= near || dist >= far) {
        return 1.0;
    }
    vec3 dir = rel / dist;
    vec3 f;
    vec3 r;
    vec3 u;
    int face;
    float ax = abs(dir.x);
    float ay = abs(dir.y);
    float az = abs(dir.z);
    if (ax >= ay && ax >= az) {
        if (dir.x > 0.0) {
            face = 0;
            f = vec3(1.0, 0.0, 0.0);
            r = vec3(0.0, 0.0, 1.0);
            u = vec3(0.0, 1.0, 0.0);
        } else {
            face = 1;
            f = vec3(-1.0, 0.0, 0.0);
            r = vec3(0.0, 0.0, -1.0);
            u = vec3(0.0, 1.0, 0.0);
        }
    } else if (ay >= ax && ay >= az) {
        if (dir.y > 0.0) {
            face = 2;
            f = vec3(0.0, 1.0, 0.0);
            r = vec3(1.0, 0.0, 0.0);
            u = vec3(0.0, 0.0, -1.0);
        } else {
            face = 3;
            f = vec3(0.0, -1.0, 0.0);
            r = vec3(1.0, 0.0, 0.0);
            u = vec3(0.0, 0.0, 1.0);
        }
    } else if (dir.z > 0.0) {
        face = 4;
        f = vec3(0.0, 0.0, 1.0);
        r = vec3(-1.0, 0.0, 0.0);
        u = vec3(0.0, 1.0, 0.0);
    } else {
        face = 5;
        f = vec3(0.0, 0.0, -1.0);
        r = vec3(1.0, 0.0, 0.0);
        u = vec3(0.0, 1.0, 0.0);
    }
    vec3 p = rel + n * POINT_SHADOW_NORMAL_BIAS;
    float z = dot(p, f);
    if (z <= near) {
        return 1.0;
    }
    // Negative viewport height flips NDC Y into image V (top = 0).
    vec2 ndc = vec2(dot(p, r), dot(p, u)) / z;
    vec2 uv = vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 1.0;
    }
    float depth_ref = (far * (z - near)) / ((far - near) * z) - POINT_SHADOW_BIAS;
    float layer = float(slot % MAX_SHADOWED_LIGHTS * 6 + face);
    float sum = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 tap = uv + vec2(float(x), float(y)) * texel;
            sum += textureLod(point_shadow_maps, vec4(tap, layer, depth_ref), 0.0);
        }
    }
    return sum / 9.0;
}

// Integer lattice hash. A `sin` hash of large values can give one corner a
// different result in each of the cells that share it, which drew hard edges.
float hash12(vec2 cell) {
    uvec2 q = uvec2(ivec2(cell)) * uvec2(1597334673u, 3812015801u);
    uint n = (q.x ^ q.y) * 1597334673u;
    return float(n) * (1.0 / 4294967295.0);
}
// Ruido de valor interpolado: sin la interpolación cada celda es un cuadro.
float value_noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 s = f * f * (3.0 - 2.0 * f);
    float a = hash12(i);
    float b = hash12(i + vec2(1.0, 0.0));
    float c = hash12(i + vec2(0.0, 1.0));
    float d = hash12(i + vec2(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

// Two octaves turned against the world axes over a warped domain: plain value
// noise cut by a threshold shows its square lattice from above.
float patch_noise(vec2 p) {
    p += 0.8 * (vec2(value_noise(p * 1.3 + vec2(5.2, 1.3)), value_noise(p * 1.3 + vec2(1.7, 9.2))) - 0.5);
    return value_noise(mat2(0.8, 0.6, -0.6, 0.8) * p) * 0.6
        + value_noise(mat2(0.6, -0.8, 0.8, 0.6) * p * 2.7 + 17.0) * 0.4;
}

// Las fotos (sobre todo Stone) ya vienen oscuras. `pow(sRGB, 2.2)` las deja
// negras y la nieve, con el IBL del cielo, revienta en cian. El terreno NO
// decodifica sRGB (los modelos sí, en el bloque de materiales más abajo):
// comparte el array UNORM con ellos pero estas fotos ya vienen calibradas en
// crudo, y un color plano hace que el sol se lea.
//
// `textureGrad` con derivadas de mundo: si el LOD ve el índice de capa, Grass
// (primera foto, junto al checker) se mezcla con la capa 0 y se ve a cuadros.
// Layers in the order of `TERRAIN_LAYERS`. Each one repeats at the real size of
// its library material (`tileMeters`).
const float TERRAIN_TILE[8] = float[8](1.4, 2.5, 2.0, 2.0, 2.0, 2.0, 1.3, 2.3);
const vec3 TERRAIN_TINT[8] = vec3[8](
    vec3(0.31, 0.52, 0.24),  // grass
    vec3(0.47, 0.33, 0.18),  // dirt
    vec3(0.62, 0.40, 0.26),  // clay
    vec3(0.77, 0.68, 0.45),  // sand
    vec3(0.48, 0.46, 0.44),  // stone
    vec3(0.90, 0.92, 0.94),  // snow
    vec3(0.10, 0.08, 0.06),  // mud
    vec3(0.20, 0.36, 0.17)); // forest floor
// Layers below this weight are not sampled.
const float LAYER_CUTOFF = 0.01;

// Weights of the X, Y and Z planar projections. Ground up to about 25 degrees
// keeps the top one alone. The light tier blends only in a narrow band around
// 45 degrees, so it almost always pays for a single projection.
vec3 projection_weights(vec3 n, bool lite) {
    vec3 w = pow(abs(n), vec3(lite ? 16.0 : 4.0));
    w /= w.x + w.y + w.z;
    w = max(w - (lite ? 0.15 : 0.05), 0.0);
    return w / (w.x + w.y + w.z);
}

// Large patches of light and shade that hide the repetition of the tiles
// without stretching them (two octaves of value noise, no texture reads). The
// height enters both axes so that walls vary too.
float macro_shade(vec3 p) {
    vec2 q = (p.xz + p.y * 0.7) * 0.055;
    return mix(0.86, 1.12, patch_noise(q));
}

// `v_material_maps` codifica en cada componente el array y la capa del mapa
// (-1 = sin mapa, >= 0 = array estándar, <= -2 = lado de modelos). El bit de
// etiqueta de CPU (`0x8000_0000`) no se puede enviar tal cual: en `f32` el paso
// de la mantisa a 2^31 es 256, así que la capa se perdería.
bool has_material_map(float encoded) {
    return encoded >= -0.5 || encoded <= -1.5;
}

vec4 sample_material_map(float encoded, vec2 uv) {
    if (encoded <= -1.5) {
        return texture(map_model_tex, vec3(uv, -encoded - 2.0));
    }
    return texture(map_std_tex, vec3(uv, encoded));
}

// Decodificación sRGB→lineal exacta (curva por tramos) para albedo/emisivo.
// Los arrays GPU son UNORM y una misma imagen BC7/RGBA mezcla albedo o
// emisivo (color) con MR/AO (datos), así que no puede haber formato sRGB por
// imagen: la conversión va aquí y solo en esos dos canales. Las constantes
// coinciden con `decode_bc5`/`normal_z_byte` de bcn.rs (ver su test espejo).
float srgb_to_linear(float c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}

vec3 srgb_to_linear3(vec3 c) {
    return vec3(srgb_to_linear(c.r), srgb_to_linear(c.g), srgb_to_linear(c.b));
}

// Normal map en firmado tangente, listo para el TBN (el caller no aplica
// ningún *2-1; ambos caminos devuelven la misma convención):
//   - b2 (BC5): x/y llegan cuantizados lineales 0..1 (firmado = v*2-1, sin
//     curva); z = sqrt(max(0, 1-x²-y²)) con x/y SIN escalar.
//   - RGBA (estándar/modelo): xyz*2-1 una sola vez, z incluida en la textura.
// Después, xy *= normalScale (glTF `normalTexture.scale`, en
// `v_emissive_factor.w`); z queda como reconstruida/textura y el caller
// normaliza. Escala 0 (w sin rellenar) → 1.0.
vec3 sample_normal_map(float encoded, vec2 uv, float normal_scale) {
    float s = normal_scale > 0.0 ? normal_scale : 1.0;
    if (encoded <= -1.5) {
        vec2 xy = texture(map_normal_tex, vec3(uv, -encoded - 2.0)).rg * 2.0 - 1.0;
        float nz = sqrt(max(1.0 - dot(xy, xy), 0.0));
        return vec3(xy * s, nz);
    }
    vec3 signed_nm = sample_material_map(encoded, uv).xyz * 2.0 - 1.0;
    return vec3(signed_nm.xy * s, signed_nm.z);
}

// Figures carry no usable tangents (and their meshes can be edited freely), so
// their frame comes from screen derivatives. Library maps are OpenGL style:
// +Y points to the top of the image, towards decreasing v.
mat3 derivative_frame(vec3 n) {
    vec3 dp1 = dFdx(v_world);
    vec3 dp2 = dFdy(v_world);
    vec2 duv1 = dFdx(v_uv);
    vec2 duv2 = dFdy(v_uv);
    vec3 dp2perp = cross(dp2, n);
    vec3 dp1perp = cross(n, dp1);
    float facing = dot(dp1, dp2perp) < 0.0 ? -1.0 : 1.0;
    vec3 t = (dp2perp * duv1.x + dp1perp * duv2.x) * facing;
    vec3 b = -(dp2perp * duv1.y + dp1perp * duv2.y) * facing;
    float scale = inversesqrt(max(max(dot(t, t), dot(b, b)), 1e-20));
    return mat3(t * scale, b * scale, n);
}

struct TerrainSurface {
    vec3 albedo;
    float roughness;
    // Weight of the sun highlight: vegetation is matte.
    float specular;
    vec3 normal;
};

// Value noise and its gradient, from the same four corners.
vec3 value_noise_grad(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 s = f * f * (3.0 - 2.0 * f);
    vec2 ds = 6.0 * f * (1.0 - f);
    float a = hash12(i);
    float b = hash12(i + vec2(1.0, 0.0));
    float c = hash12(i + vec2(0.0, 1.0));
    float d = hash12(i + vec2(1.0, 1.0));
    float k = a - b - c + d;
    return vec3(a + (b - a) * s.x + (c - a) * s.y + k * s.x * s.y,
        ds * vec2(b - a + k * s.y, c - a + k * s.x));
}

const float PEBBLE_CELL = 0.24;

// At most one pebble per cell, kept inside it, so one lookup is enough.
// `shade` is its own brightness; `slope` is the gradient of its dome.
float pebble_at(vec2 p, float density, out vec2 slope, out float shade) {
    vec2 q = p / PEBBLE_CELL;
    vec2 cell = floor(q);
    slope = vec2(0.0);
    shade = hash12(cell + vec2(17.0, 59.0));
    if (hash12(cell + vec2(131.0, 7.0)) >= density) {
        return 0.0;
    }
    float radius = 0.14 + 0.24 * hash12(cell + vec2(3.0, 97.0));
    vec2 jitter = vec2(hash12(cell + vec2(71.0, 13.0)), hash12(cell + vec2(29.0, 83.0)));
    vec2 d = (q - cell - radius - jitter * (1.0 - 2.0 * radius)) / radius;
    float d2 = dot(d, d);
    if (d2 >= 1.0) {
        return 0.0;
    }
    slope = -0.9 * d;
    return 1.0 - smoothstep(0.65, 1.0, d2);
}

// Thin grooves along the middle level of a warped noise. Returns their
// coverage; `slope` is the gradient of a groove 1 cm deep.
float crack_at(vec2 p, out vec2 slope) {
    const float SCALE = 2.3;
    const float WIDTH = 0.035;
    vec2 q = p * SCALE;
    q += vec2(value_noise(q * 2.3), value_noise(q * 2.3 + 41.0)) * 0.35;
    vec3 v = value_noise_grad(q);
    float away = v.x - 0.5;
    float t = clamp(abs(away) / WIDTH, 0.0, 1.0);
    slope = 0.01 * SCALE * (6.0 * t * (1.0 - t) / WIDTH) * sign(away) * v.yz;
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

// Pebbles and cracks without geometry, on flat ground near the camera only:
// they fade as soon as a pixel covers a few centimetres.
void ground_detail(inout TerrainSurface surface, float k[8], vec3 n, float footprint) {
    float fade = (1.0 - smoothstep(0.012, 0.04, footprint)) * smoothstep(0.6, 0.8, n.y);
    if (fade <= 0.0) {
        return;
    }
    float stony = clamp(k[0] * 0.05 + k[1] * 0.5 + k[2] * 0.2 + k[3] * 0.07 + k[4] * 0.35
        + k[6] * 0.35 + k[7] * 0.08, 0.0, 1.0);
    float cracked = clamp(k[1] * 0.45 + k[2] * 0.9 + k[4], 0.0, 1.0);
    vec2 bump = vec2(0.0);
    // Patches, so that neither covers the ground evenly.
    float patches = patch_noise(v_world.xz * 0.21 + 11.0);
    if (cracked > 0.05) {
        vec2 slope;
        float amount = fade * cracked * smoothstep(0.45, 0.7, patches);
        float line = crack_at(v_world.xz, slope) * amount;
        surface.albedo *= 1.0 - 0.4 * line;
        bump += slope * amount;
    }
    vec2 slope;
    float shade;
    float stone = pebble_at(v_world.xz, stony * (1.6 - patches * 1.2), slope, shade) * fade;
    if (stone > 0.0) {
        surface.albedo = mix(surface.albedo, vec3(0.42, 0.39, 0.34) * (0.55 + 0.8 * shade), stone * 0.8);
        surface.roughness = mix(surface.roughness, 0.75, stone);
        bump = mix(bump, slope * fade, stone);
    }
    surface.normal = normalize(surface.normal - vec3(bump.x, 0.0, bump.y));
}

// Dry and lush stretches of vegetation, tens of metres wide.
vec3 vegetation_tone(float vegetation) {
    if (vegetation < LAYER_CUTOFF) {
        return vec3(1.0);
    }
    float dry = smoothstep(0.3, 0.7, patch_noise(v_world.xz * 0.021 + 31.0));
    vec3 tone = mix(vec3(0.88, 0.98, 1.04), vec3(1.22, 1.07, 0.74), dry);
    return mix(vec3(1.0), tone, vegetation);
}

// Splat of one chunk column of the terrain.
struct TerrainSplat {
    vec2 uv;
    float layer;
    float tile;
    float forest_tile;
    // Base colour layer when the scene uniform carries none.
    float base;
    // Peso de roca de cueva, 0..1.
    float cave_rock;
};

// `dx`/`dy` are the screen derivatives of `v_world`: the caller takes them in
// uniform control flow.
TerrainSurface terrain_materials(vec3 n, TerrainSplat splat, vec3 dx, vec3 dy) {
    // Atlas de splats: la capa del array estándar se parte en 16×16 tiles y el
    // lado del tile sigue al de la capa (64 px con el array a 1024, 32 px con el
    // de 512 del tier Low): `textureSize` da el lado vivo, así que el mismo
    // shader vale para los dos. `v_tex.y` es el índice local (0..255) y el
    // inset de medio texel (`(tile_px - 1) / tile_px` + `0.5 / tile_px`) evita
    // sangrar al tile vecino.
    // Borde irregular de la roca de cueva; 0 y 1 no se mueven.
    float cave_rock = splat.cave_rock;
    if (cave_rock > 0.0 && cave_rock < 1.0) {
        float ragged = patch_noise(v_world.xz * 0.9 + v_world.y * 0.7) * 0.65
            + patch_noise(v_world.xz * 3.1 - v_world.y * 2.3) * 0.35 - 0.5;
        cave_rock = smoothstep(0.2, 0.8,
            cave_rock + ragged * 6.0 * cave_rock * (1.0 - cave_rock));
    }
    vec2 tile_uv = clamp(splat.uv, 0.0, 1.0);
    // = SPLAT_ATLAS_TILES de engine-3d (`worldgen/types.rs`).
    const float SPLAT_ATLAS_TILES = 16.0;
    float tile_px = float(textureSize(map_std_tex, 0).x) / SPLAT_ATLAS_TILES;
    float tile = floor(splat.tile + 0.5);
    float tx = mod(tile, SPLAT_ATLAS_TILES);
    float tz = floor(tile / SPLAT_ATLAS_TILES);
    vec2 splat_uv = (vec2(tx, tz) + tile_uv * ((tile_px - 1.0) / tile_px) + 0.5 / tile_px)
        / SPLAT_ATLAS_TILES;
    float splat_layer = max(splat.layer, 0.0);
    vec4 w = textureLod(map_std_tex, vec3(splat_uv, splat_layer), 0.0);
    // Splat secundario (mismo atlas/capa): R = peso de bosque.
    float forest_tile = floor(splat.forest_tile + 0.5);
    float ftx = mod(forest_tile, SPLAT_ATLAS_TILES);
    float ftz = floor(forest_tile / SPLAT_ATLAS_TILES);
    vec2 forest_splat_uv = (vec2(ftx, ftz) + tile_uv * ((tile_px - 1.0) / tile_px) + 0.5 / tile_px)
        / SPLAT_ATLAS_TILES;
    float forest_w = textureLod(map_std_tex, vec3(forest_splat_uv, splat_layer), 0.0).r;
    // El uniforme manda. `v_tex.w` se queda en 0 cuando el IOR del terreno pisa
    // la capa, y base 0 es el checker del editor: solo Grass (base+0) se ve a cuadros.
    // `depth_plane.w` = capa base de color + 256 * capa base de normales.
    float code = floor(u.depth_plane.w + 0.5);
    float normal_base = floor(code / 256.0);
    float base = code - normal_base * 256.0;
    if (base < 0.5) {
        base = floor(splat.base + 0.5);
    }
    // Capa 0 = checker del editor. Si el uniforme o el IOR se quedan en 0,
    // Grass no puede usar esa capa: se salta a 1 (aislamiento verde).
    if (base < 0.5) {
        base = 1.0;
    }
    float slope = clamp(1.0 - n.y, 0.0, 1.0);
    float dirt_k = smoothstep(0.12, 0.38, slope);
    vec2 clay_p = v_world.xz * 0.04;
    float clay_k = (1.0 - dirt_k) * smoothstep(0.60, 0.76, patch_noise(clay_p));
    float covered = w.r + w.g + w.b + w.a + forest_w;
    float mud_w = max(1.0 - covered, 0.0);
    float sum = max(covered + mud_w, 0.001);
    float ground_w = w.r / sum;
    // Pesos por capa, en el orden de `TERRAIN_LAYERS`.
    float k[8] = float[8](
        ground_w * (1.0 - clay_k) * (1.0 - dirt_k),
        ground_w * dirt_k,
        ground_w * clay_k * (1.0 - dirt_k),
        w.b / sum,
        w.g / sum,
        w.a / sum,
        mud_w / sum,
        forest_w / sum);
    for (int i = 0; i < 8; i++) {
        k[i] *= 1.0 - cave_rock;
    }
    k[4] += cave_rock;
    // A lo lejos el relieve desaparece y la rugosidad sube, sin destellos.
    // `light_params.zw` = distancias del LOD; w = 0 con el LOD apagado.
    float far_k = u.light_params.w > 0.0
        ? smoothstep(u.light_params.z, u.light_params.w, distance(v_world, u.cam_pos.xyz))
        : 0.0;
    // Normal maps are absent on the light tier (Low textures and Android).
    bool relief = normal_base > 0.5;
    float strength = 1.0 - far_k;
    vec3 axis = projection_weights(n, !relief);
    float used = 0.0;
    for (int i = 0; i < 8; i++) {
        used += k[i] < LAYER_CUTOFF ? 0.0 : k[i];
    }
    vec4 mixed = vec4(0.0);
    vec3 bent = vec3(0.0);
    // 0 = X walls, 1 = ground and ceilings, 2 = Z walls. +U follows `right` and
    // the top of the image follows `up`.
    for (int a = 0; a < 3; a++) {
        if (axis[a] <= 0.0) {
            continue;
        }
        vec2 p = a == 0 ? vec2(v_world.z, -v_world.y)
            : a == 1 ? v_world.xz : vec2(v_world.x, -v_world.y);
        vec2 px = a == 0 ? vec2(dx.z, -dx.y) : a == 1 ? dx.xz : vec2(dx.x, -dx.y);
        vec2 py = a == 0 ? vec2(dy.z, -dy.y) : a == 1 ? dy.xz : vec2(dy.x, -dy.y);
        vec2 bump = vec2(0.0);
        for (int i = 0; i < 8; i++) {
            if (k[i] < LAYER_CUTOFF) {
                continue;
            }
            float weight = axis[a] * k[i] / used;
            float tile_m = TERRAIN_TILE[i];
            vec2 uv = p / tile_m;
            vec2 gx = px / tile_m;
            vec2 gy = py / tile_m;
            vec4 s = textureGrad(map_std_tex, vec3(uv, base + float(i)), gx, gy);
            mixed += vec4(mix(TERRAIN_TINT[i], s.rgb, 0.62), s.a) * weight;
            if (relief && far_k < 1.0) {
                vec3 normal_uv = vec3(uv, normal_base + float(i));
                bump += (textureGrad(map_std_tex, normal_uv, gx, gy).rg * 2.0 - 1.0) * weight;
            }
        }
        vec3 right = a == 0 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
        vec3 up = a == 1 ? vec3(0.0, 0.0, -1.0) : vec3(0.0, 1.0, 0.0);
        right -= n * dot(n, right);
        up -= n * dot(n, up);
        bent += right * inversesqrt(max(dot(right, right), 1e-4)) * bump.x
            + up * inversesqrt(max(dot(up, up), 1e-4)) * bump.y;
    }

    TerrainSurface surface;
    surface.albedo = mixed.rgb * macro_shade(v_world) * vegetation_tone(k[0] + k[7]);
    surface.roughness = clamp(mix(mixed.a, max(mixed.a, 0.45), far_k), 0.08, 1.0);
    // Only mud is wet: the roughness maps made every dry layer look like plastic.
    float matte = clamp(1.0 - k[6], 0.0, 1.0);
    surface.roughness = mix(surface.roughness, 1.0, matte);
    surface.specular = 1.0 - matte;
    float nz = sqrt(max(1.0 - dot(bent, bent), 0.04));
    surface.normal = relief ? normalize(n * nz + bent * strength) : n;
    if (relief && cave_rock < 0.5) {
        ground_detail(surface, k, n, max(length(dx), length(dy)));
    }
    return surface;
}

// Weight of the terrain material on the lower part of a model resting on it,
// with the same noisy edge as between terrain materials.
float ground_blend_weight() {
    float reach = v_blend.y;
    if (reach <= 0.0 || v_blend.x >= reach * 1.5) {
        return 0.0;
    }
    float height = v_blend.x + (patch_noise(v_world.xz * 3.5 + v_world.y * 2.0) - 0.5) * reach;
    return 1.0 - smoothstep(reach * 0.35, reach, height);
}

// LOD cross-fade: the two levels keep complementary pixels of a fixed
// screen-space noise. `fade` is `alpha_params.w` (see `lod_transition.rs`).
bool lod_fade_discards(float fade) {
    if (fade == 0.0) {
        return false;
    }
    float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    if (fade > 0.0) {
        return noise >= fade;
    }
    return noise < (fade < -1.0 ? -fade - 1.0 : -fade);
}

void main() {
    if (lod_fade_discards(v_alpha_params.w)) {
        discard;
    }
    // Primera persona: recorta la geometria dentro del radio alrededor del ojo.
    // u.cam_pos.w = 0 fuera de play, asi que el recorte solo actua en FP.
    // Oculta el interior del rostro del Player sin depender de su malla.
    if (u.cam_pos.w > 0.0 && distance(v_world, u.cam_pos.xyz) < u.cam_pos.w) {
        discard;
    }
    vec3 n = normalize(v_normal);
    bool terrain = v_flag.z > 3.5 && v_flag.z < 4.5;
    // Fantasma de colocación: alpha uniforme y sin el Fresnel de cristal del pase blend.
    bool ghost = v_flag.z > 4.5 && v_flag.z < 5.5;
    // Muros/triggers del editor: quad de dos caras que comparte normal. Se orienta
    // hacia la cámara para que ambas caras reciban la misma luz.
    bool plane_wall = v_flag.z > 0.24 && v_flag.z < 0.26;
    if (plane_wall) {
        vec3 wall_to_eye = normalize(u.cam_pos.xyz - v_world);
        if (dot(n, wall_to_eye) < 0.0) {
            n = -n;
        }
    }
    vec3 v = normalize(u.cam_pos.xyz - v_world);
    bool water = v_flag.z > 5.5 && v_flag.z < 6.5;
    // Glass figures (opaque-alphaMode figures painted by the blend pass) draw with
    // cull NONE and depth writes. Only the viewer-facing side may contribute: back
    // faces have dot(n, v) < 0, which drives Fresnel to 1 and turned the far side
    // opaque/tinted according to triangle order. Mesh normals are outward (the
    // vertex shaders use the inverse transpose, also under negative scale), so the
    // test works for hollow, merged and skinned shapes without relying on winding.
    // Two-sided materials keep both faces: glTF BLEND (hair), water, ghosts and
    // plane walls/triggers.
    bool glass = pc.pass_kind >= 0.5 && !ghost && !plane_wall && !terrain && !water
        && v_alpha_params.y < 0.5;
    if (glass && dot(n, v) <= 0.0) {
        discard;
    }
    // depth_plane.z: 0 = Off, 1 = SSR, 2 = RT. RT sigue siendo "reflejos activos" con >= 0.5,
    // pero SSR se distingue con ~= 1.0 para conservar el especular directo y las sondas como
    // fallback (el composite SSR no deja misses negros). El camino RT no cambia.
    int refl_mode = int(clamp(u.depth_plane.z + 0.5, 0.0, 2.0));
    bool ssr_mode = refl_mode == 1;
    bool rt_mode = refl_mode == 2;
    vec4 albedo_s;
    vec3 albedo;
    float ao = 1.0;
    vec3 emissive = vec3(0.0);
    // Las sombras usan la normal de la malla: la de detalle daría acné.
    vec3 shadow_n = n;
    float terrain_roughness = 1.0;
    float terrain_specular = 1.0;
    float ground_k = 0.0;
    TerrainSurface ground;
    vec3 world_dx = dFdx(v_world);
    vec3 world_dy = dFdy(v_world);
    if (terrain) {
        // Cara vista desde dentro (aleros, bordes recortados): la normal se
        // orienta hacia la cámara antes de medir la pendiente y la luz.
        vec3 to_eye = normalize(u.cam_pos.xyz - v_world);
        if (dot(n, to_eye) < 0.0) {
            n = -n;
        }
        // uv.x >= 1.5: cave triangle (uv.x + 2). Its tangent carries the rock
        // weight as (1 - w, w, 0), so the rock fades in from the mouth.
        bool cave = v_uv.x >= 1.5;
        float cave_rock = cave
            ? clamp(v_tangent.y / max(v_tangent.x + v_tangent.y, 1e-4), 0.0, 1.0)
            : 0.0;
        TerrainSplat splat = TerrainSplat(vec2(cave ? v_uv.x - 2.0 : v_uv.x, v_uv.y),
            v_tex.x, v_tex.y, v_tex.z, v_tex.w, cave_rock);
        TerrainSurface surface = terrain_materials(n, splat, world_dx, world_dy);
        shadow_n = n;
        n = surface.normal;
        terrain_roughness = surface.roughness;
        terrain_specular = surface.specular;
        albedo = surface.albedo;
        albedo_s = vec4(albedo, 1.0);
    } else {
        float layer = max(v_tex.x, 0.0);
        albedo_s = texture(albedo_tex, vec3(v_uv, layer));
        // Albedo: bytes sRGB de la fuente muestreados UNORM → lineal aquí (los
        // factores glTF ya son lineales). El alfa no se toca.
        albedo_s.rgb = srgb_to_linear3(albedo_s.rgb) * v_base_color_factor.rgb;
        albedo_s.a *= v_base_color_factor.a;
        albedo = albedo_s.rgb;
        if (has_material_map(v_material_maps.z)) {
            // Emisivo: misma decodificación; sin mapa el factor ya es lineal.
            emissive = srgb_to_linear3(sample_material_map(v_material_maps.z, v_uv).rgb) * v_emissive_factor.rgb;
        } else {
            emissive = v_emissive_factor.rgb;
        }
        if (has_material_map(v_material_maps.y)) {
            ao = sample_material_map(v_material_maps.y, v_uv).r;
        }
        if (has_material_map(v_material_maps.w)) {
            vec3 nm = sample_normal_map(v_material_maps.w, v_uv, v_emissive_factor.w);
            if (v_alpha_params.z > 0.5) {
                n = normalize(derivative_frame(n) * nm);
            } else {
                vec3 t = normalize(v_tangent.xyz);
                t = normalize(t - n * dot(n, t));
                vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
                n = normalize(mat3(t, b, n) * nm);
            }
        }
        ground_k = ground_blend_weight();
        if (ground_k > 0.0) {
            vec3 ground_n = normalize(vec3(-v_blend.z, 1.0, -v_blend.w));
            float tile = mod(v_blend_splat.x, 256.0);
            TerrainSplat splat = TerrainSplat((v_world.xz - v_blend_splat.yz) * v_blend_splat.w,
                floor(v_blend_splat.x / 256.0), tile, tile + 1.0, 0.0, 0.0);
            ground = terrain_materials(ground_n, splat, world_dx, world_dy);
            albedo = mix(albedo, ground.albedo, ground_k);
            ao = mix(ao, 1.0, ground_k);
            emissive *= 1.0 - ground_k;
            n = normalize(mix(n, ground.normal, ground_k));
        }
    }
    // Water: two crossing ripples tilt the normal; no vertex work, also at rest.
    if (water) {
        float t = u.aura_color.w;
        vec2 p = v_world.xz;
        float a = dot(p, vec2(2.1, 1.3)) + t * 1.6;
        float b = dot(p, vec2(-1.1, 2.7)) + t * 2.3;
        vec2 slope = vec2(2.1, 1.3) * cos(a) * 0.025 + vec2(-1.1, 2.7) * cos(b) * 0.018;
        // Rivers carry their direction in the tangent, with negative handedness:
        // two half-period offset samples scroll downstream without seams.
        if (v_tangent.w < 0.0) {
            vec2 flow = v_tangent.xz / max(length(v_tangent.xz), 1e-4) * 3.0;
            slope = vec2(0.0);
            for (int i = 0; i < 2; ++i) {
                float phase = fract(t * 0.6 + 0.5 * float(i));
                vec2 q = p - flow * phase + 1.7 * float(i);
                float weight = 1.0 - abs(2.0 * phase - 1.0);
                slope += weight * (vec2(2.1, 1.3) * cos(dot(q, vec2(2.1, 1.3))) * 0.035 +
                                   vec2(-1.1, 2.7) * cos(dot(q, vec2(-1.1, 2.7))) * 0.025);
            }
        }
        n = normalize(n - vec3(slope.x, 0.0, slope.y));
    }
    float roughness = clamp(v_flag.w < 0.0 ? 0.5 : v_flag.w, 0.04, 1.0);
    if (terrain) {
        roughness = terrain_roughness;
    } else {
        shadow_n = n;
    }
    float metallic = terrain ? 0.0 : clamp(v_tex.y, 0.0, 1.0);
    if (!terrain && has_material_map(v_material_maps.x)) {
        vec4 mr = sample_material_map(v_material_maps.x, v_uv);
        // glTF: G = roughness, B = metallic; factors are already in roughness/metallic.
        roughness = clamp(roughness * mr.g, 0.04, 1.0);
        metallic = clamp(metallic * mr.b, 0.0, 1.0);
    }
    if (ground_k > 0.0) {
        roughness = mix(roughness, ground.roughness, ground_k);
        metallic *= 1.0 - ground_k;
        terrain_specular = mix(1.0, ground.specular, ground_k);
    }
    vec3 l = normalize(u.light_dir.xyz);
    vec3 h = normalize(l + v);
    float ndotl = max(dot(n, l), 0.0);
    float ndotv = max(dot(n, v), 0.001);
    float ndoth = max(dot(n, h), 0.0);
    float vdotH = clamp(dot(v, h), 0.0, 1.0);
    float shadow = shadow_pcf(v_world, shadow_n);
    float ambient = clamp(u.light_dir.w, 0.0, 1.0);
    // `light_params.y` es la oscuridad de sombra (0 = sin oscurecer, 1 = negro).
    // En zona iluminada shadow=1 -> factor 1; en zona oculta shadow=0 -> 1 - darkness.
    float shadow_darkness = clamp(u.light_params.y, 0.0, 1.0);
    float shadow_factor = 1.0 - shadow_darkness * (1.0 - shadow);

    // Proyección del medio sobre esta superficie: muestreamos la transmitancia en el punto
    // del mundo. T baja donde el humo/niebla intercepta la luz solar antes de llegar al suelo.
    if (u.light_color.w > 0.5 && vol.params.w > 0.0) {
        vec3 vu = (v_world - vol.center.xyz) / (2.0 * vol.half_extent.xyz) + 0.5;
        if (all(greaterThanEqual(vu, vec3(0.0))) && all(lessThanEqual(vu, vec3(1.0)))) {
            shadow_factor *= mix(1.0, clamp(texture(volume_light, vu).r, 0.0, 1.0), vol.params.w);
        }
    }

    // PBR metálico-rugoso (GGX / Schlick). Usa los datos existentes: albedo, roughness,
    // metallic y normal. En RT se suprime el especular directo del sol (el composite RT
    // pinta la reflexión); en SSR/Off se conserva.
    vec3 f0 = mix(vec3(0.04), albedo, metallic);
    float a = roughness * roughness;
    float a2 = a * a;
    float denom = (ndoth * ndoth) * (a2 - 1.0) + 1.0;
    float D = a2 / max(3.14159265 * denom * denom, 0.0001);
    float k = ((roughness + 1.0) * (roughness + 1.0)) * 0.125;
    float Gv = ndotv / max(ndotv * (1.0 - k) + k, 0.0001);
    float Gl = ndotl / max(ndotl * (1.0 - k) + k, 0.0001);
    float G = Gv * Gl;
    vec3 F = f0 + (1.0 - f0) * pow(clamp(1.0 - vdotH, 0.0, 1.0), 5.0);
    vec3 specular = (D * G * F) / max(4.0 * ndotv * max(ndotl, 0.0001), 0.0001);
    vec3 kS = F;
    vec3 kD = (vec3(1.0) - kS) * (1.0 - metallic);

    // Point lights (MaterialKind::Light): same GGX/Schlick model as the sun,
    // with smooth range falloff and optional omnidirectional shadows.
    vec3 point_diffuse = vec3(0.0);
    vec3 point_spec = vec3(0.0);
    int point_count = int(clamp(pl.header.x, 0.0, float(MAX_POINT_LIGHTS)));
    for (int i = 0; i < point_count; i++) {
        vec3 light_pos = pl.lights[i].position_range.xyz;
        float range = pl.lights[i].position_range.w;
        vec3 delta = light_pos - v_world;
        float dist = length(delta);
        if (range <= 1e-4 || dist >= range) {
            continue;
        }
        vec3 light_dir = delta / max(dist, 1e-4);
        float ndotl_p = max(dot(n, light_dir), 0.0);
        if (ndotl_p <= 0.0) {
            continue;
        }
        float atten = point_attenuation(dist, range);
        float shadow_p = 1.0;
        // `shadow_info.x < 0` means the light does not cast shadows: skip the
        // lookup entirely. Converting `-1.0 + 0.5` to int truncates toward zero
        // and would otherwise sample slot 0 even for unshadowed lights.
        if (pl.lights[i].shadow_info.x >= 0.0) {
            int slot = int(floor(pl.lights[i].shadow_info.x + 0.5));
            shadow_p = point_shadow(v_world, shadow_n, pl.lights[i].shadow_pos_near.xyz, range, pl.lights[i].shadow_pos_near.w, slot);
        }
        float weight = atten * shadow_p * ndotl_p;
        if (weight <= 0.0) {
            continue;
        }
        vec3 radiance_p = pl.lights[i].color_intensity.rgb * pl.lights[i].color_intensity.w;
        vec3 h_p = normalize(light_dir + v);
        float ndoth_p = max(dot(n, h_p), 0.0);
        float vdoth_p = clamp(dot(v, h_p), 0.0, 1.0);
        float denom_p = (ndoth_p * ndoth_p) * (a2 - 1.0) + 1.0;
        float Dp = a2 / max(3.14159265 * denom_p * denom_p, 0.0001);
        float Gl_p = ndotl_p / max(ndotl_p * (1.0 - k) + k, 0.0001);
        vec3 Fp = f0 + (1.0 - f0) * pow(clamp(1.0 - vdoth_p, 0.0, 1.0), 5.0);
        vec3 spec_p = (Dp * Gv * Gl_p * Fp) / max(4.0 * ndotv * max(ndotl_p, 0.0001), 0.0001);
        vec3 kD_p = (vec3(1.0) - Fp) * (1.0 - metallic);
        point_diffuse += kD_p * albedo * radiance_p * weight;
        if (!(rt_mode && !terrain)) {
            point_spec += spec_p * radiance_p * weight * terrain_specular;
        }
    }

    vec3 radiance = u.light_color.rgb * u.light_params.x;
    // El composite RT no refleja el terreno seco: conserva el brillo del sol.
    vec3 direct_spec = rt_mode && !terrain ? vec3(0.0) : specular * radiance * ndotl * shadow_factor * terrain_specular;
    // Difuso Lambert (sin 1/pi) para conservar calibración de luz existente.
    vec3 direct_diffuse = kD * albedo * radiance * ndotl * shadow_factor;
    // Ambiente difuso simple (sin IBL difusa separada todavía); mantiene legibilidad.
    // Metal puro sin entorno local (sin peso de sonda o fuera de su volumen): sin difusa
    // y con el ambiente atenuado quedaría negro; un suelo propio proporcional a metallic
    // deja leer su albedo. Con sonda muestreada el término de abajo manda y esto es 0.
    float metal_ambient_floor = (u.jitter.z > 0.0 && v_tex.z >= 0.0) ? 0.0 : 0.35 * metallic;
    vec3 ambient_lit = albedo * radiance * (ambient * mix(1.0, 0.35, metallic) + metal_ambient_floor) * ao;
    vec3 lit = ambient_lit + direct_diffuse + direct_spec + point_diffuse + point_spec;

    // IBL especular de sondas: no es una luz. `v_tex.z` es la ranura (-1 = fuera
    // del volumen → no se aplica). El peso va en `jitter.z`.
    // En RT el composite pinta la banda reflectiva (roughness ≤ 0.35) y el cubemap se suprimía
    // para no duplicar el reflejo. En SSR las sondas se conservan como FALLBACK: si la marcha
    // falla, el composite devuelve esta escena (con spec y probes) en vez de un negro.
    vec3 probe_spec = vec3(0.0);
    if (!terrain && u.jitter.z > 0.0) {
        float probe_index = v_tex.z;
        bool rt_owns_spec = rt_mode && roughness <= 0.35;
        if (probe_index >= 0.0 && !rt_owns_spec) {
            vec3 probe_dir = normalize(mix(n, reflect(-v, n), clamp(1.0 - roughness, 0.0, 1.0)));
            vec3 env = texture(probe_cube, vec4(probe_dir, probe_index)).rgb;
            vec3 fresnel = clamp(f0 + (1.0 - f0) * pow(1.0 - ndotv, 5.0), 0.0, 1.0);
            float gloss = clamp(1.0 - roughness, 0.0, 1.0);
            // `fresnel` ya lleva F0 (= albedo en metales): un tinte extra por albedo
            // lo aplicaría dos veces y apagaría el acero (albedo²) frente al cromo.
            probe_spec = env * fresnel * gloss * u.jitter.z;
            lit += probe_spec;
        }
    }
    if (!terrain) {
        lit += emissive;
    } else if (!rt_mode) {
        // Brillo rasante del cielo en suelo mojado (el terreno no tiene sondas).
        float wet = 1.0 - smoothstep(0.15, 0.45, roughness);
        float sky = 0.04 + 0.96 * pow(1.0 - ndotv, 5.0);
        lit += radiance * ambient * sky * wet * 0.5;
    }
    float flag = v_flag.x;
    float rim = pow(1.0 - max(dot(n, v), 0.0), 2.5);
    if (flag > 7.5) {
        // Aura de interacción: color libre elegido en el tooltip.
        vec3 aura = u.aura_color.rgb;
        lit = mix(lit, aura, 0.16);
        lit += aura * rim * 0.35;
    } else if (flag > 1.5) {
        // flag 2.0 = azul del hover del editor.
        vec3 aura = vec3(0.12, 0.60, 0.88);
        lit = mix(lit, aura, 0.16);
        lit += aura * rim * 0.35;
    } else if (flag > 0.5) {
        lit = mix(lit, vec3(1.0, 0.75, 0.10), 0.16);
        lit += vec3(1.0, 0.80, 0.15) * rim * 0.35;
    }
    // Muros/triggers: opacidad plana e idéntica en ambas caras (ignora el alpha de
    // la textura, que los dejaría casi invisibles por un lado).
    float alpha = (ghost || plane_wall) ? v_flag.y : albedo_s.a * v_flag.y;
    float fresnel = pow(1.0 - max(dot(n, v), 0.0), 5.0);
    // alphaMode glTF de la pieza (0 OPAQUE, 1 MASK, 2 BLEND). Un corte fijo 0.98
    // para todos borraría en el pase opaco el pelo MASK/BLEND con alfa parcial:
    //   MASK:  solo pase opaco, descarte bajo su alphaCutoff.
    //   BLEND: solo pase blend (el lote ya lo manda allí), sin corte 0.98.
    //   OPAQUE: reparto 0.98 entre pases.
    float alpha_mode = v_alpha_params.y;
    if (!ghost) {
        if (alpha < 0.02) {
            discard;
        }
        if (alpha_mode > 1.5) {
            if (pc.pass_kind < 0.5) {
                discard;
            }
        } else if (alpha_mode > 0.5) {
            if (pc.pass_kind >= 0.5) {
                discard;
            }
            // Mips average alpha away; compensate so distant foliage keeps its leaves.
            float mip = v_tex.x >= 0.0 ? textureQueryLod(albedo_tex, v_uv).x : 0.0;
            if (alpha * (1.0 + mip * 0.25) < v_alpha_params.x) {
                discard;
            }
        } else {
            if (pc.pass_kind < 0.5 && alpha < 0.98) {
                discard;
            }
            if (pc.pass_kind >= 0.5 && alpha >= 0.98) {
                discard;
            }
        }
    }
    // Fresnel en el pase transparente: el centro se ve a través y los bordes se vuelven
    // opacos, que es lo que da el aspecto de cristal. Va tras el discard para no alterar
    // la selección de pase (opaco vs. blend). El fantasma no es cristal: alpha plano.
    if (pc.pass_kind >= 0.5 && !ghost && !plane_wall && alpha_mode < 0.5) {
        alpha = mix(alpha, min(1.0, alpha + 0.80), fresnel);
    }
    // The blend pass uses straight alpha (SRC_ALPHA, ONE_MINUS_SRC_ALPHA): out_color.rgb is
    // multiplied by alpha, so glass highlights/reflections faded with low alpha. Split the
    // specular terms and compensate their alpha attenuation for glass-like opaque-mode
    // surfaces only (opaque pass and non-glass BLEND materials are unchanged):
    // blended highlight = alpha*H + alpha*H*(1-alpha)/alpha = H.
    if (pc.pass_kind >= 0.5 && !ghost && !plane_wall && alpha_mode < 0.5 && alpha < 0.98) {
        vec3 glass_spec = direct_spec + point_spec + probe_spec;
        lit += glass_spec * ((1.0 - alpha) / max(alpha, 0.02));
    }
    out_color = vec4(lit, alpha);
    out_normal_rough = vec4(n * 0.5 + 0.5, roughness);
    // w = flag de material reflectivo: SurfacePbr (`v_flag.w` = roughness >= 0, o -1 sin PBR).
    // RT y Off usan un gate de 0.35. En SSR se marcan TODOS los SurfacePbr sin
    // tope duro: el limite real lo aplica `roughness_support` del preset en ssr.frag. El terreno
    // sigue excluido de SSR.
    float reflective = 0.0;
    if (!terrain && v_flag.w >= 0.0 && ground_k < 0.5) {
        reflective = (ssr_mode || v_flag.w <= 0.35) ? 1.0 : 0.0;
    }
    // En superficies transparentes reflectivas, albedo.a codifica el Fresnel en 0.55..1
    // para que composite module la fuerza del reflejo. El gate >= 0.5 de SSR/RT sigue pasando.
    if (reflective > 0.5 && alpha < 0.98) {
        reflective = mix(0.55, 1.0, fresnel);
    }
    // Los charcos entran en SSR y RT; el terreno seco sigue fuera.
    if (terrain && refl_mode > 0 && roughness <= 0.3) {
        reflective = 1.0;
    }
    out_albedo = vec4(albedo, reflective);
    out_world = vec4(v_world, metallic);
    vec2 curr = v_curr.xy / v_curr.w;
    vec2 prev = v_prev.xy / v_prev.w;
    out_velocity = curr - prev;
}
