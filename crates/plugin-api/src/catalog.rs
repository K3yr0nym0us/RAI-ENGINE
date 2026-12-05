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
        id: "local-ai-assistant",
        name: "RAI-AGENT (OpenCode)",
        description: "Assistant powered by OpenCode. Reads only the docs/ai editor guides and acts on the UI with dedicated tools. Free models by default; OpenCode Go token enables paid models.",
        version: "2.0.0",
        size_label: "~125 MB (OpenCode runtime)",
    },
    PluginCatalogEntry {
        id: "world-gen",
        name: "World Generator",
        description: "Generación procedural de mundos 3D: Marching Cubes con superficies suaves, montañas, lagos, ríos, cuevas y biomas configurables con semilla determinista.",
        version: "2.0.0",
        size_label: "~0.2 MB (rai_worldgen_plugin.zip)",
    },
];
