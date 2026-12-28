#version 450
#extension GL_EXT_multiview : enable

layout(location = 0) in vec3 position;
// VBO compacto (24 B): normal y tangente llegan octaédricas en `snorm16` y las UV en
// `f16` (el formato `R16G16_SFLOAT` las expande solo, por eso `vec2` no cambia).
layout(location = 1) in ivec2 normal_oct;
layout(location = 2) in vec2 uv;
layout(location = 3) in ivec2 tangent_oct;
layout(location = 4) in vec4 model0;
layout(location = 5) in vec4 model1;
layout(location = 6) in vec4 model2;
layout(location = 7) in vec4 model3;
layout(location = 8) in vec4 flag_pad;
layout(location = 9) in vec4 tex_layer_pad;
layout(location = 10) in vec4 base_color_factor;
layout(location = 11) in vec4 emissive_factor;
layout(location = 12) in vec4 material_maps;
layout(location = 13) in vec4 alpha_params;
// x = ground height under the instance origin, yz = slope, w = blend height.
layout(location = 14) in vec4 blend_ground;
layout(location = 15) in vec4 blend_splat;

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
    vec4 depth_plane;
    vec4 shadow_bias;
} u;

// Seis VP de sonda. Bloque independiente para NO cambiar el layout de `Scene` (lo comparten
// forward.frag / depth_only.frag / shadow.vert) ni sus offsets. Solo activo en el pase multiview.
layout(set = 0, binding = 4) uniform ProbeFaces {
    mat4 face_vp[6];
} probe_faces;
layout(constant_id = 0) const bool PROBE_MULTIVIEW = false;

layout(location = 0) out vec3 v_world;
layout(location = 1) out vec3 v_normal;
layout(location = 2) out vec2 v_uv;
layout(location = 3) out vec4 v_flag;
layout(location = 4) flat out vec4 v_tex;
layout(location = 5) out vec4 v_curr;
layout(location = 6) out vec4 v_prev;
layout(location = 7) flat out vec4 v_base_color_factor;
layout(location = 8) flat out vec4 v_emissive_factor;
layout(location = 9) flat out vec4 v_material_maps;
layout(location = 10) out vec4 v_tangent;
layout(location = 11) flat out vec4 v_alpha_params;
layout(location = 12) flat out vec4 v_blend_splat;
layout(location = 13) out vec4 v_blend;

// Octaédrico `snorm16` → dirección unitaria. Espejo exacto de `mesh::oct_decode`.
vec3 oct_to_direction(ivec2 raw) {
    vec2 e = vec2(raw) / 32767.0;
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    float fold = max(-n.z, 0.0);
    n.x += (n.x >= 0.0) ? -fold : fold;
    n.y += (n.y >= 0.0) ? -fold : fold;
    return normalize(n);
}

void main() {
    mat4 model = mat4(model0, model1, model2, model3);
    vec4 world = model * vec4(position, 1.0);
    mat3 linear_m = mat3(model);
    vec3 normal = oct_to_direction(normal_oct);
    // El bit 0 de la segunda componente guarda la handedness: en 24 B no hay otro hueco.
    // Perderlo dejaría invertidos los normal maps de las islas con UV espejadas.
    float handedness = ((tangent_oct.y & 1) != 0) ? 1.0 : -1.0;
    vec3 tangent_dir = oct_to_direction(ivec2(tangent_oct.x, tangent_oct.y & ~1));
    // La normal se transforma con la inversa traspuesta: con `mat3(model)` se
    // deforma mal bajo escala no uniforme. La tangente es una dirección de la
    // superficie y usa la parte lineal.
    vec3 n = transpose(inverse(linear_m)) * normal;
    vec3 t = linear_m * tangent_dir;
    v_world = world.xyz;
    v_normal = n;
    v_tangent = vec4(t, handedness);
    v_uv = uv;
    v_flag = flag_pad;
    v_tex = tex_layer_pad;
    v_curr = u.view_proj_stable * world;
    v_prev = u.prev_view_proj * world;
    v_base_color_factor = base_color_factor;
    v_emissive_factor = emissive_factor;
    v_material_maps = material_maps;
    v_alpha_params = alpha_params;
    v_blend_splat = blend_splat;
    float ground = blend_ground.x + dot(blend_ground.yz, world.xz - model3.xz);
    v_blend = vec4(world.y - ground, blend_ground.w, blend_ground.yz);
    mat4 vp = u.view_proj;
    if (PROBE_MULTIVIEW) {
        vp = probe_faces.face_vp[gl_ViewIndex];
    }
    gl_Position = vp * world;
}
