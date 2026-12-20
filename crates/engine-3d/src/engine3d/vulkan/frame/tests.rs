use super::renderer::texture_array_bindings;
use super::*;

#[test]
fn ssaa_extent_scales_and_clamps_uniformly() {
    let viewport = vk::Extent2D {
        width: 800,
        height: 600,
    };
    assert_eq!(
        supersampled_extent(viewport, 1.0, 4096),
        viewport,
        "1× no cambia el extent"
    );
    assert_eq!(
        supersampled_extent(viewport, 2.0, 4096),
        vk::Extent2D {
            width: 1600,
            height: 1200
        }
    );
    // El límite se aplica a la vez en ambos ejes para no distorsionar el aspecto.
    let capped = supersampled_extent(
        vk::Extent2D {
            width: 1000,
            height: 500,
        },
        4.0,
        2000,
    );
    assert_eq!(capped.width, 2000);
    assert_eq!(capped.height, 1000);
}

#[test]
fn sin_array_de_modelos_los_bindings_reptien_el_estandar() {
    // Caso que se rompía: al crecer el array estándar b1 conservaba la vista vieja.
    let bindings = texture_array_bindings(1u32, None, None, None, None);
    assert_eq!(bindings.standard, 1, "b0 es el array estándar");
    assert_eq!(
        bindings.model, 1,
        "sin array de modelos b1 repite el estándar vigente"
    );
    assert_eq!(
        bindings.normal, 1,
        "sin array de normales b2 repite el estándar vigente"
    );
    assert_eq!(
        bindings.mid_model, 1,
        "sin array intermedio b1 del set intermedio repite el de modelos"
    );
    assert_eq!(bindings.mid_normal, 1);
}

#[test]
fn con_array_de_modelos_b1_es_el_de_modelos() {
    let bindings = texture_array_bindings(1u32, Some(2), None, None, None);
    assert_eq!(bindings.standard, 1, "b0 sigue siendo el estándar");
    assert_eq!(bindings.model, 2, "b1 usa el array de modelos");
    assert_eq!(
        bindings.normal, 1,
        "sin array de normales b2 sigue en el estándar"
    );
    assert_eq!(
        bindings.mid_model, 2,
        "sin array intermedio se usa el de modelos en su lugar"
    );
}

#[test]
fn con_array_de_normales_b2_es_el_bc5() {
    let bindings = texture_array_bindings(1u32, Some(2), Some(3), None, None);
    assert_eq!(bindings.model, 2, "b1 usa el array de modelos");
    assert_eq!(bindings.normal, 3, "b2 usa el array de normales");
}

#[test]
fn el_array_intermedio_se_enlaza_en_su_set_y_no_pisa_al_principal() {
    let bindings = texture_array_bindings(1u32, Some(2), Some(3), Some(4), Some(5));
    assert_eq!(bindings.model, 2, "el principal sigue en su binding");
    assert_eq!(bindings.normal, 3);
    assert_eq!(bindings.mid_model, 4, "el intermedio va al set intermedio");
    assert_eq!(bindings.mid_normal, 5);
}

#[test]
fn blas_cache_eviction_uses_age_and_wraps_cleanly() {
    // A fresh entry survives; an entry older than max_age is evicted.
    assert!(!blas_cache_entry_stale(10, 10, 120));
    assert!(!blas_cache_entry_stale(10, 10 + 120, 120));
    assert!(blas_cache_entry_stale(10, 10 + 121, 120));
    // The u32 frame clock wraps without evicting entries seen one frame ago.
    assert!(!blas_cache_entry_stale(u32::MAX, 0, 120));
    assert!(blas_cache_entry_stale(u32::MAX - 1, 120, 120));
}
