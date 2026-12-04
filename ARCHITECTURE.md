## Arquitectura

* **`rer_engine_launcher` (`apps/launcher`):** selector de proyectos escrito con `winit + egui + Vulkan/Ash`. Al elegir un proyecto lanza `rer_engine_editor` como proceso hijo, se oculta y reaparece cuando el editor se cierra. Ejecuta `VelopackApp` como primera instrucción de `main()` y comprueba actualizaciones en un hilo secundario.
* **`rer_engine_editor` (`apps/editor`):** editor `egui` que hospeda `rer_engine_2d`/`rer_engine_3d` in-process sobre el mismo `SharedGpu`.
* **`rer-engine-core` (`crates/core`):** tipos base, IPC, i18n, texto, preferencias y utilidades compartidas.
* **`rer-engine-vulkan` (`crates/vulkan`):** contexto Ash, `SharedGpu`, swapchain, buffers e imágenes.
* **`rer-engine-ui` (`crates/ui`):** tema, widgets, acordeones y subida de texturas de egui.
* **`rer-plugin-api` (`crates/plugin-api`):** ABI C estable, descriptor genérico, capacidades y catálogo de plugins.
* **`rer-plugin-host` (`crates/plugin-host`):** estado, descarga, verificación, instalación y carga dinámica de plugins.
* **`rer-engine-2d` / `rer-engine-3d` (`crates/engine-2d`, `crates/engine-3d`):** motores independientes; shaders compartidos en `shaders/`.
* **`rer-worldgen` (`plugins/worldgen`):** primer plugin nativo instalable (`cdylib`); su única export pública es `rer_plugin_entry_v1`.
