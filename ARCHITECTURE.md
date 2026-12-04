## Arquitectura

* **`rer_engine_launcher` (proceso principal):** selector de proyectos escrito con `winit + egui + Vulkan/Ash`. Al elegir un proyecto lanza `rer_engine_editor` como proceso hijo, se oculta y reaparece cuando el editor se cierra. Ejecuta `VelopackApp` como primera instrucción de `main()` y comprueba actualizaciones en un hilo secundario.
* **`rer_engine_editor`:** editor `egui` que hospeda `rer_engine_2d`/`rer_engine_3d` in-process sobre el mismo `SharedGpu`.
* **`rer-engine-core`:** infraestructura compartida (contexto Vulkan, buffers, IPC, preferencias, texturas egui).
* **`rer-worldgen`:** generación procedural como plugin nativo (`cdylib`).