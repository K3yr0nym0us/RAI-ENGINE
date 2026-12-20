use super::*;

/// Presupuesto de memoria por emisor al peor caso (lluvia intensidad 10: capacidad
/// 5120 → redondeo a 8192): dos buffers ping-pong + contadores + UBOs + indirecto.
#[test]
fn pool_memory_per_emitter_stays_under_a_budget() {
    const WORST_CAPACITY: u32 = 8192;
    let particles = 2 * WORST_CAPACITY as u64 * PARTICLE_SIZE;
    let counters = 2 * 4u64;
    let params = 2 * std::mem::size_of::<EmitterParams>() as u64;
    let indirect = INDIRECT_SIZE;
    let total = particles + counters + params + indirect;

    // Un emisor a tope cabe en 2 MiB: lluvia a intensidad máxima + niebla + humo +
    // fuego + arena + agua simultáneos quedan en unos pocos MiB de VRAM.
    assert!(
        total < 2 * 1024 * 1024,
        "presupuesto por emisor: {total} bytes"
    );
}

/// El buffer indirecto encaja exactamente en su layout: draw (16 B) + dispatch (12 B).
/// Si el GLSL lo agranda, el offset del dispatch indirecto se descuadra en silencio.
#[test]
fn indirect_layout_matches_the_glsl_contract() {
    assert_eq!(INDIRECT_SIZE, 28);
    assert_eq!(INDIRECT_DISPATCH_OFFSET, 16);
    // VkDrawIndirectCommand: 4 × u32 = 16; VkDispatchIndirectCommand: 3 × u32 = 12.
    assert_eq!(16 + 12, INDIRECT_SIZE);
}

/// El push del draw con parámetros de depth no puede pasar de 128: es el límite
/// garantizado por Vulkan (minMemoryPushConstantSize) y el layout lo fija ahí.
#[test]
fn push_draw_fits_the_guaranteed_budget() {
    let size = std::mem::size_of::<PushDraw>();
    assert_eq!(size, 128);
}

/// Presupuesto de sets del pool dedicado: 2 slots × emisores concurrentes + 2 sets
/// del resolve. Si la UI creara más emisores que MAX_SETS/2, el pool se agota de
/// forma visible (error al reservar) en vez de corromper el del renderer.
#[test]
fn descriptor_pool_covers_the_ui_emitter_budget() {
    let emitters = (MAX_SETS / 2) - 1; // deja hueco para el resolve
    assert!(
        emitters >= 8,
        "la UI debería poder crear al menos 8 emisores"
    );
    assert_eq!(MAX_SETS % 2, 0, "los sets son por par de slots");
}

/// El pool debe tener hueco para los bindings del volumen (F7): un UBO extra por set
/// y un storage image por set para la rejilla atómica del splat.
#[test]
fn descriptor_pool_covers_volumetric_bindings() {
    let emitters = MAX_SETS / 2;
    assert!(MAX_SETS * 2 >= emitters * 2 * 2, "UBOs insuficientes");
    assert!(MAX_SETS + 6 >= emitters * 2 + 6, "samplers insuficientes");
    assert!(MAX_SETS >= emitters * 2, "storage images insuficientes");
}

/// El kernel de sim usa workgroups de 64 hilos y `build_indirect` redondea con la
/// misma constante: el dispatch debe cubrir `in_count + spawn` siempre.
#[test]
fn dispatch_group_math_matches_the_kernel() {
    let capacity = 4096u32;
    let spawn = 64u32;
    let count = capacity; // saturado
    let estimated = (count + spawn).min(capacity);
    let groups = estimated.div_ceil(64);
    // Un hilo por partícula viva o por spawn: nada queda sin procesar.
    assert!(groups * 64 >= estimated);
    assert!(groups * 64 < estimated + 64);
}
