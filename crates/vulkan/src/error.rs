use std::fmt;

/// Error de inicialización o de frame Vulkan (mensajes en español, para el log y el editor).
#[derive(Debug, Clone)]
pub struct VulkanError {
    pub message: String,
}

impl VulkanError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for VulkanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for VulkanError {}

/// Fallos que dejan la GPU inutilizable y deben verse siempre.
fn is_critical_gpu_failure(result: ash::vk::Result) -> bool {
    matches!(
        result,
        ash::vk::Result::ERROR_DEVICE_LOST
            | ash::vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
            | ash::vk::Result::ERROR_OUT_OF_HOST_MEMORY
    )
}

pub fn vk_error(action: &str, result: ash::vk::Result) -> VulkanError {
    // Solo los fallos críticos se registran aquí: el resto ya los reporta el
    // motor con contexto (evento de error o frame), sin duplicar líneas.
    if is_critical_gpu_failure(result) {
        log::error!("Fallo crítico de GPU al {action}: {result:?}");
    }
    VulkanError::new(format!(
        "No se pudo {action} (Vulkan {result:?}).\n\n\
         Sugerencias:\n\
         • Instala o actualiza los controladores de tu tarjeta gráfica (NVIDIA / AMD / Intel).\n\
         • Comprueba Vulkan en terminal: `vulkaninfo` o `vkcube`.\n\
         • Reinicia el editor después de instalar drivers."
    ))
}
