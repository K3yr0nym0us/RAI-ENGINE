use super::super::config::UiHudRect;
use super::types::{HudAnimationConfig, HudAnimationTransform, HudElementAnimation};

/// Aplica la transformación de animación a un rect HUD **en espacio
/// autorado** (NDC): offset en px de referencia 1080 y escala sobre el centro.
/// `+offset_y_px` del evaluador es hacia abajo en pantalla ⇒ se resta en NDC.
pub fn hud_rect_with_transform(rect: UiHudRect, tr: HudAnimationTransform) -> UiHudRect {
    if tr.is_identity() {
        return rect;
    }
    let k = 2.0 / super::super::config::HUD_REFERENCE_HEIGHT_PX;
    UiHudRect {
        center_x: rect.center_x + tr.offset_x_px * k,
        center_y: rect.center_y - tr.offset_y_px * k,
        width: rect.width * tr.scale.max(0.0),
        height: rect.height * tr.scale.max(0.0),
    }
}

/// Aplica la transformación de animación a los vértices de un objeto HUD en
/// espacio autorado: escala sobre el centro del bbox + offset en px 1080.
/// `+offset_y_px` es hacia abajo ⇒ se resta en NDC.
pub fn hud_vertices_with_transform(vertices: &mut [[f32; 2]], tr: HudAnimationTransform) {
    if tr.is_identity() || vertices.is_empty() {
        return;
    }
    let [mut min_x, mut min_y] = vertices[0];
    let [mut max_x, mut max_y] = vertices[0];
    for v in vertices.iter() {
        min_x = min_x.min(v[0]);
        min_y = min_y.min(v[1]);
        max_x = max_x.max(v[0]);
        max_y = max_y.max(v[1]);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let k = 2.0 / super::super::config::HUD_REFERENCE_HEIGHT_PX;
    let dx = tr.offset_x_px * k;
    let dy = -tr.offset_y_px * k;
    for v in vertices.iter_mut() {
        *v = [
            cx + (v[0] - cx) * tr.scale + dx,
            cy + (v[1] - cy) * tr.scale + dy,
        ];
    }
}

/// Easing interno suave (smoothstep): 0 en 0, 1 en 1, tangente nula fuera.
fn smoothstep(phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// Evalúa la animación en el tiempo `t` (segundos desde su inicio).
///
/// Semántica:
/// - Antes de `delay` se mantiene el estado inicial (fase 0).
/// - Con `looping`, el tiempo local envuelve con `(t - delay) % duration`.
/// - Sin loop, la fase se clampea a 1 (queda en el estado final; en
///   `Pulse`/`Float` el final de ciclo es la identidad).
/// - Duración no positiva/no finita, `t` no finito o animación `None`
///   devuelven la identidad.
pub fn animation_transform(cfg: HudAnimationConfig, t: f32) -> HudAnimationTransform {
    if !cfg.animation.is_animated() || !cfg.duration.is_finite() || cfg.duration <= 0.0 {
        return HudAnimationTransform::IDENTITY;
    }
    if !t.is_finite() {
        return HudAnimationTransform::IDENTITY;
    }
    let delay = if cfg.delay.is_finite() && cfg.delay > 0.0 {
        cfg.delay
    } else {
        0.0
    };
    let local = (t - delay).max(0.0);
    let phase = if cfg.looping {
        (local % cfg.duration) / cfg.duration
    } else {
        (local / cfg.duration).clamp(0.0, 1.0)
    };
    let eased = smoothstep(phase);
    // En fase 1 el ciclo cierra exacto en identidad (evita el residuo de
    // `sin(2π)` en `f32`).
    let wave = if phase >= 1.0 {
        0.0
    } else {
        (phase * std::f32::consts::TAU).sin()
    };
    match cfg.animation {
        HudElementAnimation::None => HudAnimationTransform::IDENTITY,
        HudElementAnimation::FadeIn => HudAnimationTransform {
            alpha: eased,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::FadeOut => HudAnimationTransform {
            alpha: 1.0 - eased,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::SlideInFromBottom => HudAnimationTransform {
            alpha: eased,
            offset_y_px: 48.0 * (1.0 - eased),
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::ScaleIn => HudAnimationTransform {
            alpha: eased,
            scale: 0.6 + 0.4 * eased,
            ..HudAnimationTransform::IDENTITY
        },
        // Un ciclo senoidal completo por duración: escala ±8% y alfa
        // 1 → 0.8 → 1. Con loop=false el primer ciclo termina en identidad.
        HudElementAnimation::Pulse => HudAnimationTransform {
            alpha: if phase >= 1.0 {
                1.0
            } else {
                0.9 + 0.1 * (phase * std::f32::consts::TAU).cos()
            },
            scale: 1.0 + 0.08 * wave,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::Float => HudAnimationTransform {
            offset_y_px: 8.0 * wave,
            ..HudAnimationTransform::IDENTITY
        },
    }
}
