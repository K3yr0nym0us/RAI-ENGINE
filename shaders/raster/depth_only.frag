#version 450

// Pase de solo-profundidad (sin adjuntos de color).
//
// Con MSAA el G-buffer se dibuja contra imágenes multisampleadas y se resuelve sobre las 1×; la
// profundidad multisampleada se descarta, así que `targets.depth` se rellena volviendo a rasterizar
// la geometría opaca. Este fragment shader NO escribe colores: solo repite el `discard` del alfa
// cortado de `forward.frag`, para que la profundidad coincida con la imagen resuelta. Sin él, las
// hojas/cristales con alfa escribirían profundidad donde el color no pinta nada.

layout(location = 0) in vec3 v_world;
layout(location = 2) in vec2 v_uv;
layout(location = 4) flat in vec4 v_tex;
layout(location = 11) flat in vec4 v_alpha_params;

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

layout(set = 1, binding = 0) uniform sampler2DArray albedo_tex;

layout(push_constant) uniform Push {
    uint joint_base;
    float pass_kind;
} pc;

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
    // Mismo recorte por radio que `forward.frag`: la geometría del rostro que
    // no se pinta en color tampoco debe escribir profundidad.
    if (u.cam_pos.w > 0.0 && distance(v_world, u.cam_pos.xyz) < u.cam_pos.w) {
        discard;
    }
    vec4 albedo_s = texture(albedo_tex, vec3(v_uv, max(v_tex.x, 0.0)));
    if (albedo_s.a < 0.02) {
        discard;
    }
    // Mismo umbral de corte que el pase opaco de `forward.frag`.
    if (pc.pass_kind < 0.5 && albedo_s.a < 0.98) {
        discard;
    }
}
