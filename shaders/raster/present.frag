#version 450

layout(location = 0) in vec2 v_uv;
layout(set = 0, binding = 0) uniform sampler2D source_tex;
// a = flags (pixelated, vhs, blur, black_and_white)
// b = (pixel_scale, vhs_intensity, blur_radius_px, border_thickness_px)
// c = border_color RGBA
// d = (source_width, source_height, time_s, color_borders_enabled)
layout(push_constant) uniform Push {
    vec4 a;
    vec4 b;
    vec4 c;
    vec4 d;
} pc;
layout(location = 0) out vec4 out_color;

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Fetch base con el blur aplicado (gaussiana 3x3). Es la única lectura de la
// imagen fuente: pixelado y VHS transforman la UV y vuelven a esta función,
// así el orden de composición es blur -> pixelado -> VHS -> B/N -> bordes.
vec3 fetch_color(vec2 uv) {
    if (pc.a.z < 0.5 || pc.b.z <= 0.0) {
        return texture(source_tex, uv).rgb;
    }
    vec2 texel = pc.b.z / max(pc.d.xy, vec2(1.0));
    vec3 center = texture(source_tex, uv).rgb * 0.25;
    vec3 color = center;
    color += texture(source_tex, uv + vec2(texel.x, 0.0)).rgb * 0.125;
    color += texture(source_tex, uv - vec2(texel.x, 0.0)).rgb * 0.125;
    color += texture(source_tex, uv + vec2(0.0, texel.y)).rgb * 0.125;
    color += texture(source_tex, uv - vec2(0.0, texel.y)).rgb * 0.125;
    color += texture(source_tex, uv + vec2(texel.x, texel.y)).rgb * 0.0625;
    color += texture(source_tex, uv + vec2(texel.x, -texel.y)).rgb * 0.0625;
    color += texture(source_tex, uv + vec2(-texel.x, texel.y)).rgb * 0.0625;
    color += texture(source_tex, uv + vec2(-texel.x, -texel.y)).rgb * 0.0625;
    return color;
}

void main() {
    // El viewport del motor tiene la altura negativa (para que las matrices NDC estilo wgpu del
    // HUD/gizmos y la proyección `perspective_rh` del port sigan valiendo). Con ese viewport, un
    // triángulo full-screen que muestree `v_uv` escribe espejado en Y: la fila 0 de la imagen de
    // origen terminaba en la última fila del swapchain.
    //
    // El G-buffer ya se guarda upright (fila 0 = arriba del mundo), así que TODOS los pases
    // fullscreen, incluido este, debe muestrear en `1.0 - v_uv.y` para ser copias neutras. Antes
    // sólo `present` volteaba y el resultado dependía de cuántos pases hubiera en la cadena: por
    // eso activar reflejos invertía la pantalla entera.
    vec2 uv = vec2(v_uv.x, 1.0 - v_uv.y);

    // Pixelado PS1: cuantizar la UV a una rejilla más gruesa que la salida.
    vec2 sample_uv = uv;
    if (pc.a.x > 0.5) {
        vec2 grid = max(pc.d.xy / max(pc.b.x, 1.0), vec2(1.0));
        sample_uv = (floor(uv * grid) + 0.5) / grid;
    }

    vec3 color;
    if (pc.a.y > 0.5) {
        // VHS: ondulación horizontal mínima, aberración cromática por canales.
        float intensity = clamp(pc.b.y, 0.0, 1.0);
        vec2 vhs_uv = sample_uv;
        vhs_uv.x += sin(sample_uv.y * pc.d.y * 0.35 + pc.d.z * 7.0) * 0.0015 * intensity;
        float ca = 0.0025 * intensity;
        color.r = fetch_color(vhs_uv + vec2(ca, 0.0)).r;
        color.g = fetch_color(vhs_uv).g;
        color.b = fetch_color(vhs_uv - vec2(ca, 0.0)).b;
        // Scanlines alternas + ruido animado leve + viñeta suave.
        float scan = 1.0 - intensity * 0.22 * (0.5 + 0.5 * sin(sample_uv.y * pc.d.y * 3.14159265));
        color *= scan;
        float noise = hash12(floor(sample_uv * pc.d.xy) + vec2(fract(pc.d.z) * 61.0, floor(pc.d.z) * 17.0));
        color += (noise - 0.5) * 0.08 * intensity;
        vec2 centered = sample_uv - 0.5;
        color *= 1.0 - intensity * 0.35 * dot(centered, centered);
    } else {
        color = fetch_color(sample_uv);
    }

    // Blanco y negro por luminancia.
    if (pc.a.w > 0.5) {
        float lum = dot(color, vec3(0.299, 0.587, 0.114));
        color = vec3(lum);
    }

    // Bordes de color: franja de `border_thickness` px en los 4 lados. El
    // alfa del color mezcla el borde sobre la imagen.
    if (pc.d.w > 0.5 && pc.d.w < 1.5 && pc.b.w > 0.0) {
        vec2 px = uv * pc.d.xy;
        float t = pc.b.w;
        if (px.x < t || px.y < t || px.x > pc.d.x - t || px.y > pc.d.y - t) {
            color = mix(color, pc.c.rgb, clamp(pc.c.a, 0.0, 1.0));
        }
    }

    // Under water (d.w == 2): the whole view takes the liquid tint `c`.
    if (pc.d.w > 1.5) {
        color = mix(color, color * 0.4 + pc.c.rgb * 0.6, clamp(pc.c.a, 0.0, 1.0));
    }

    out_color = vec4(color, 1.0);
}
