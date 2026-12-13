//! Elección persistida de la capa de validación de Vulkan.
//!
//! La capa se habilita al crear la `VkInstance`: cambiarla en caliente exigiría
//! recrear device y swapchain. El check «Vulkan» de la consola guarda la
//! preferencia y el siguiente arranque del editor la aplica.

use rai_engine_core::preferences;

/// `true` si la próxima `VkInstance` debe habilitar la validación.
///
/// Única fuente: la preferencia persistida del check; sin valor guardado, el
/// perfil de build (debug la activa por defecto). Se lee una vez al arrancar.
pub fn effective() -> bool {
    preferences::effective_vulkan_validation()
}

/// Guarda la elección para el próximo arranque del editor.
pub fn persist(enabled: bool) -> Result<(), String> {
    preferences::save_vulkan_validation(enabled)
}
