#version 450

// Vertex de SOLO sombras para mallas skinneas. No se comparte con el forward: el pase de
// sombras empuja la VP de la cascada (0..64) y la base de la paleta (64..80) en un bloque de
// 80 B, mientras que el forward usa un push de 8 B. Un mismo shader no puede declarar los dos
// bloques porque el rango declarado debe caber en el layout del pipeline que lo usa.

layout(location = 0) in vec3 position;
// VBO compacto (40 B), mismo layout que `skinned.vert`.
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
// El pipeline de sombras reutiliza la spec completa de vértices skinned (stride 144), así que
// entrega también el material de instancia. Este pase solo escribe profundidad: los inputs se
// declaran para que la capa de validación no avise de atributos no consumidos, pero no se leen.
layout(location = 12) in vec4 base_color_factor;
layout(location = 13) in vec4 emissive_factor;
layout(location = 14) in vec4 material_maps;
// Base de paleta POR INSTANCIA: mismo atributo que en `skinned.vert`
// (location 16, offset 160 de `SkinnedInstanceData`). El pase de sombras
// instancia igual que el forward, así que la sombra coincide con el raster.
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

layout(set = 2, binding = 0) readonly buffer Joints {
    mat4 palette[];
};

layout(push_constant) uniform CascadePush {
    mat4 view_proj;   // 0..64: matriz luz?proyecci?n de la cascada
    vec4 joint_base;  // 64..80: x = base de la paleta del caster
} pc;

layout(location = 0) out vec3 v_world;
layout(location = 1) out vec3 v_normal;
layout(location = 2) out vec2 v_uv;
layout(location = 3) out vec4 v_flag;
layout(location = 4) flat out vec4 v_tex;
layout(location = 5) out vec4 v_curr;
layout(location = 6) out vec4 v_prev;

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
    // La base viene por instancia (location 16), no por draw: los casters
    // instanciados leen cada uno su paleta, igual que en el forward. El campo
    // homónimo del push constant queda declarado por layout pero sin uso.
    uint base = joint_base_in.x;
    // Mismos pesos renormalizados que la pasada de color: si aquí no se normaliza, la
    // sombra de una malla skinned queda un punto más pequeña que el rasterizado.
    vec4 w = weights;
    float weight_sum = w.x + w.y + w.z + w.w;
    if (weight_sum > 1e-6) {
        w /= weight_sum;
    }
    mat4 skin = palette[base + joints.x] * w.x
        + palette[base + joints.y] * w.y
        + palette[base + joints.z] * w.z
        + palette[base + joints.w] * w.w;
    mat4 model = mat4(model0, model1, model2, model3);
    vec4 world = model * skin * vec4(position, 1.0);
    v_world = world.xyz;
    v_normal = mat3(model) * mat3(skin) * oct_to_direction(normal_oct);
    v_uv = uv;
    v_flag = flag_pad;
    v_tex = tex_layer_pad;
    v_curr = u.view_proj_stable * world;
    v_prev = u.prev_view_proj * world;
    gl_Position = pc.view_proj * world;
}
