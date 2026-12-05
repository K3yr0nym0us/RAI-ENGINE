//! Elección persistida de la capa de validación de Vulkan.
//!
//! La capa se habilita al crear la `VkInstance`: cambiarla en caliente exigiría
//! recrear device y swapchain. El check «Vulkan» de la consola guarda la
//! preferencia y el siguiente arranque del editor la aplica.

use rai_engine_core::preferences;

/// `true` si la próxima `VkInstance` debe habilitar la validación.
///
/// `RAI_VK_VALIDATION` manda; si no está definida, usa la preferencia guardada
/// y, en último caso, el perfil de build (debug la activa por defecto).
pub fn effective() -> bool {
    match std::env::var("RAI_VK_VALIDATION") {
        Ok(value) => !value.is_empty() && value != "0",
        Err(_) => preferences::load_vulkan_validation().unwrap_or(cfg!(debug_assertions)),
    }
}

/// Guarda la elección para el próximo arranque del editor.
pub fn persist(enabled: bool) -> Result<(), String> {
    preferences::save_vulkan_validation(enabled)
}
