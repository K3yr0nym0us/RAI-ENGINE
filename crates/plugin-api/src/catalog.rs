//! UI catalog metadata for official plugins.
//!
//! The catalog is not the plugin ABI; it describes what the editor can offer.

/// Entry shown in the editor plugin catalog.
#[derive(Debug, Clone)]
pub struct PluginCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    #[allow(dead_code)]
    pub description: &'static str,
    pub version: &'static str,
    pub size_label: &'static str,
}

pub const CATALOG: [PluginCatalogEntry; 2] = [
    PluginCatalogEntry {
        id: "world-gen",
        name: "World Generator",
        description: "Generación procedural de mundos 3D: Marching Cubes con superficies suaves, montañas, lagos, ríos, cuevas y biomas configurables con semilla determinista.",
        version: "2.0.0",
        size_label: "~0.2 MB (rai_worldgen_plugin.zip)",
    },
    PluginCatalogEntry {
        id: "texture-upscale",
        name: "AI Texture Upscale",
        description: "Mejora texturas de modelos con IA (Real-ESRGAN ncnn-Vulkan bundled) y las reescala por tiers hasta 4096, con tile-size según la VRAM detectada.",
        version: "1.1.0",
        size_label: "~42 MB (rai-texture-upscale.zip)",
    },
];
