## Arquitectura

* **`rai_engine_launcher` (`apps/launcher`):** selector de proyectos escrito con `winit + egui + Vulkan/Ash`. Al elegir un proyecto lanza `rai_engine_editor` como proceso hijo, se oculta y reaparece cuando el editor se cierra. Ejecuta `VelopackApp` como primera instrucción de `main()` y comprueba actualizaciones en un hilo secundario.
* **`rai_engine_editor` (`apps/editor`):** editor `egui` que hospeda `rai_engine_2d`/`rai_engine_3d` in-process sobre el mismo `SharedGpu`.
* **`rai-engine-core` (`crates/core`):** tipos base, IPC, i18n, texto, preferencias y utilidades compartidas.
* **`rai-engine-vulkan` (`crates/vulkan`):** contexto Ash, `SharedGpu`, swapchain, buffers e imágenes.
* **`rai-engine-ui` (`crates/ui`):** tema, widgets, acordeones y subida de texturas de egui.
* **`rai-plugin-api` (`crates/plugin-api`):** ABI C estable, descriptor genérico, capacidades y catálogo de plugins.
* **`rai-plugin-host` (`crates/plugin-host`):** estado, descarga, verificación, instalación y carga dinámica de plugins.
* **`rai-engine-2d` / `rai-engine-3d` (`crates/engine-2d`, `crates/engine-3d`):** motores independientes; shaders compartidos en `shaders/`.
* **`rai-worldgen` (`plugins/worldgen`):** primer plugin nativo instalable (`cdylib`); su única export pública es `rai_plugin_entry_v1`.
* **`rai-engine-player-ui` (`crates/player-ui`):** HUD del jugador.
* **`rai-engine-mcp` (`crates/mcp`):** puente stdio `rai_engine_mcp` hacia el MCP del editor.
* **`rai-ai-upscale` (`plugins/ai-upscale`):** plugin de reescalado de texturas.
