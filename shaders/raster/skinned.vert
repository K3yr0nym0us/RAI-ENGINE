#version 450
#extension GL_EXT_multiview : enable

layout(location = 0) in vec3 position;
// VBO compacto (40 B): octaédricas en `snorm16`, uv y pesos en `f16` (el formato ya los
// expande), joints en `u16`.
layout(location = 1) in ivec2 normal_oct;
layout(location = 2) in vec2 uv;
layout(location = 3) in uvec4 joints;
layout(location = 4) in vec4 weights;
layout(location = 5) in ivec2 tangent_oct;
layout(location = 6) in vec4 model0;
layout(location = 7) in vec4 model1;
layout(location = 8) in vec4 model2;
layout(location = 9) in vec4 model3;
layout(location = 10) in vec4 flag_pad;
layout(location = 11) in vec4 tex_layer_pad;
layout(location = 12) in vec4 base_color_factor;
layout(location = 13) in vec4 emissive_factor;
layout(location = 14) in vec4 material_maps;
layout(location = 15) in vec4 alpha_params;
// Base de paleta POR INSTANCIA (parcheada por `prepare_uploads` en los bytes
// empaquetados): cada instancia del draw lee su propia paleta del SSBO, así
// la misma pieza puede instanciarse en varios personajes. Sustituye al
// `joint_base` por draw del push constant (que queda declarado por layout
// compartido con el fragment pero ya no se lee aquí).
layout(location = 16) in uvec4 joint_base_in;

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

// Ver `forward.vert`: bloque propio para no alterar el layout compartido de `Scene`.
layout(set = 0, binding = 4) uniform ProbeFaces {
    mat4 face_vp[6];
} probe_faces;
layout(constant_id = 0) const bool PROBE_MULTIVIEW = false;

layout(set = 2, binding = 0) readonly buffer Joints {
    mat4 palette[];
};

layout(push_constant) uniform SkinnedPush {
    uint joint_base;
    float pass_kind;
} pc;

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
// Characters never blend into the ground.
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
    // Los pesos llegan en `f16` y su suma puede desviarse un par de ulps: se renormaliza
    // aquí (una división) para que la deformación no encoja la malla.
    vec4 w = weights;
    float weight_sum = w.x + w.y + w.z + w.w;
    if (weight_sum > 1e-6) {
        w /= weight_sum;
    }
    uint joint_base = joint_base_in.x;
    mat4 skin = palette[joint_base + joints.x] * w.x
        + palette[joint_base + joints.y] * w.y
        + palette[joint_base + joints.z] * w.z
        + palette[joint_base + joints.w] * w.w;
    mat4 model = mat4(model0, model1, model2, model3);
    vec4 local = skin * vec4(position, 1.0);
    vec4 world = model * local;
    mat3 linear_m = mat3(model) * mat3(skin);
    vec3 normal = oct_to_direction(normal_oct);
    // El bit 0 de la segunda componente guarda la handedness (ver `forward.vert`).
    float handedness = ((tangent_oct.y & 1) != 0) ? 1.0 : -1.0;
    vec3 tangent_dir = oct_to_direction(ivec2(tangent_oct.x, tangent_oct.y & ~1));
    // Normal por inversa traspuesta (escala no uniforme del modelo o del hueso);
    // la tangente usa la parte lineal.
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
    v_blend_splat = vec4(0.0);
    v_blend = vec4(0.0);
    mat4 vp = u.view_proj;
    if (PROBE_MULTIVIEW) {
        vp = probe_faces.face_vp[gl_ViewIndex];
    }
    gl_Position = vp * world;
}
