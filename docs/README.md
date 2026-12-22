# Documentación RAI-ENGINE

Índice de contratos y modelos del editor. Este directorio describe **lo ya implementado**; el trabajo pendiente se anota dentro de cada documento (`status: pendiente`) y en los comentarios del código, porque los antiguos `CHECKLIST*.md` se retiraron del repo.

**Plataformas:** Windows 10/11 y Linux (X11/Wayland). macOS y WSL están fuera de alcance. La métrica GPU % por PID y los atajos globales Ctrl/Shift vía OS siguen siendo exclusivos de Windows; en Linux el panel de métricas muestra `N/A`.

### Limitaciones conocidas (Linux)

- **WSL2/WSLg:** fuera del alcance de rendimiento del motor. Si `vulkaninfo --summary` solo lista `llvmpipe` / `PHYSICAL_DEVICE_TYPE_CPU`, Vulkan renderiza en CPU (varios núcleos/alto uso de CPU y FPS bajos). `nvidia-smi` para CUDA no implica un ICD Vulkan acelerado. Para medir rendimiento real usa Windows o Linux nativo con ICD Vulkan 1.3; no instales el driver NVIDIA de Linux dentro de WSL. El ICD experimental Dozen puede exponer solo Vulkan 1.2. Para ver adaptador y aviso de software en consola: `RAI_LOG_LAYERS=vulkan`.
- **Métrica GPU % por PID:** solo Windows (PDH). En Linux el editor muestra `N/A`.
- **Ctrl/Shift globales vía OS (`GetAsyncKeyState`):** solo Windows. En Linux se usa el estado de teclado de la ventana winit (se pierde al perder foco).
- **Publicación de plugin Linux (worldgen/OpenCode):** artefacto/hash Linux pendiente de publicación; en desarrollo se instala desde build local.

**Última revisión:** 17 dic 2026 (auditoría de memoria/lifetimes: retiro diferido de `GpuBuffer`/`GpuImage` en `SharedGpu`, validación FFI de plugins, límites de decode `.raiasset`/LZ4/imágenes/Rhai y `startup_config` + orden de drop con la ventana al final — `Shadows_3D.yaml`, `Reflections_RT.yaml`, `Texture_Array_3D.yaml`, `MSAA_3D.yaml`, `Raiasset_Format.yaml`, `Plugins_Model.yaml`, `Engine_Runtime_Foundation.yaml`, `Project_Load_3D.yaml`, `ENGINE_LIMITS.md`, `RUST_QUALITY.md`). Revisión anterior: 8 dic 2026 (cambio de tier sin congelar: los arrays BC7/BC5 ya no se recrean en el sitio ni comprimen blanco en CPU, el swap se difiere al cierre del repack y el repack sube una textura por paso — `Texture_Array_3D.yaml`; un modelo en `baking_tiers` ya se puede seleccionar en el editor. Horneado de texturas por tier: un `.raiasset` por modelo y tier con el tier activo primero y los superiores en segundo plano, `bake_tier` en la cabecera y `.save` que empaqueta todos los tiers: `Raiasset_Format.yaml`; repack de material maps al cambiar de tier; límites aceptados del motor en `ENGINE_LIMITS.md`). Revisión anterior: 7 dic 2026 (tier global de texturas con hot-apply async y array 4K: `Texture_Array_3D.yaml` y `Entity_Textures.yaml`; LOD de mallas anidado en el acordeón «Texture quality» y retirada del slider de distancia de texturas: `Model_LOD_3D.yaml`; comandos de texturas por entidad eliminados del IPC); antes: 4 dic 2026 (catálogos de UI para el editor/launcher en `en`, `es`, `de`, `pt-BR`, `zh-Hans` y `ja`, selector de idioma, Noto Sans JP); antes: 26 nov 2026 (i18n del proyecto, catálogos JSON, HUD con `TextValue`/`cosmic-text`, API Rhai e IPC de idioma/locale); 24 nov 2026 (SSR 3D: marcha tradicional, sincronización Vulkan, fallback de sondas y aislamiento RT); 23 nov 2026 (array de texturas 3D con crecimiento bajo demanda: `Texture_Array_3D.yaml`); 16 nov 2026 (intro 4K del motor para el build final del juego: `Engine/branding/`, `status: pendiente`); 14 nov 2026 (World Generator); noviembre 2026 (Ash/Vulkan; LOD GLB); junio 2026 (reflejos).

## Estructura

- `yaml/engine/`: runtime, contexto del editor, IPC y política de plataforma.
- `yaml/persistence/`: `.raisave` (importa `.save` ZIP legacy), carga de proyecto y multi-escena.
- `yaml/assets/`: formato `.raiasset`.
- `yaml/rendering/`: reflejos, RT, sondas, TAA, MSAA, sombras y array de texturas.
- `yaml/gameplay/`: entidades, blueprints, física, animación, controles y proyectiles.
- `yaml/scripting/`: API Rhai y programación visual.
- `yaml/editor/`: modales, propiedades, UI del jugador, sockets y física de huesos.
- `yaml/plugins/`: sistema de plugins.
- `yaml/mcp/`: servidor MCP para control del editor/motor.
- `ai/`: asistente RAI-AGENT (OpenCode) y prompts de contexto.
- `I18N_AND_TEXT.md`: contrato transversal de idiomas, catálogos, HUD y `cosmic-text`.
- `ENGINE_LIMITS.md`: límites aceptados (horneado por tier, atlas de splats, UV en `f16`, decode `.raiasset`/imágenes/Rhai/FFI) y notas de mantenimiento (`.save` obsoletos, skinning del jugador, convención de logs, `.spv`).
- `RELEASE.md`: flujo de release y auto-actualizaciones Velopack (versión, build/update por GitHub Releases, canales estable/beta, integridad, rollback).
- Los documentos de calidad (`.md`) quedan en la raíz de `docs/`, incluido `RUST_QUALITY.md` (reglas extendidas de memoria/lifetimes, FFI y entorno).

---

## Contrato transversal: i18n y texto

[I18N_AND_TEXT.md](./I18N_AND_TEXT.md) resume el contrato implementado: manifiesto raíz `i18n`, catálogos JSON por locale/namespace, catálogos de UI embebidos en `assets/i18n/ui/` para editor y launcher, `TextValue` en HUD, `cosmic-text` con fallback Inter/Noto Arabic/Hebrew/SC/JP/Fira, cambio de idioma con invalidación del HUD, API Rhai y eventos IPC.

El alcance actual es el editor y el preview de juego; guardar `.raisave` no equivale a exportar un juego final.

---

## yaml/engine/ — Fundamentos

| Documento | Contenido |
|-----------|-----------|
| [Engine_Runtime_Foundation.yaml](./yaml/engine/Engine_Runtime_Foundation.yaml) | Ventana única del editor, GPU Vulkan, métricas; intro 4K del build de juego (`status: pendiente`) |
| [Engine_Context.yaml](./yaml/engine/Engine_Context.yaml) | Contexto del motor (documento histórico del renderer React) |
| [IPC_Protocol.yaml](./yaml/engine/IPC_Protocol.yaml) | Arranque del editor Rust, `set-locale` del launcher, `set_language`/`set_formatting_locale`, `locale_changed` |

---

## yaml/persistence/ — Proyecto y persistencia

| Documento | Contenido |
|-----------|-----------|
| [Save_Proyect_Model.yaml](./yaml/persistence/Save_Proyect_Model.yaml) | Contenedor `.raisave` (RAIS; importa `.save` ZIP legacy), Resources, manifiesto raíz sin `version`/`language`, `i18n`, guardar/cargar |
| [Project_Load_3D.yaml](./yaml/persistence/Project_Load_3D.yaml) | Carga de proyecto 3D (.raisave; importa .save ZIP legacy): `.raiasset`, burst, i18n y eventos `project_loaded_3d`/`locale_changed` |
| [Escenes_Model_3D.yaml](./yaml/persistence/Escenes_Model_3D.yaml) | Multi-escena editor 3D, dirty, `switch_editor_scene` |

---

## yaml/assets/ — Assets y formato

| Documento | Contenido |
|-----------|-----------|
| [Raiasset_Format.yaml](./yaml/assets/Raiasset_Format.yaml) | `.raiasset` / RTEX v2 (lector acepta v1..v2); `importer_version` es del asset, no del manifiesto ni del proyecto |

---

## yaml/rendering/ — Renderización 3D

| Documento | Contenido |
|-----------|-----------|
| [Reflections_3D.yaml](./yaml/rendering/Reflections_3D.yaml) | Índice reflejos: tiers, toggles, frame, IPC |
| [Reflections_SSR.yaml](./yaml/rendering/Reflections_SSR.yaml) | Screen-space reflections por tier |
| [Reflections_Probes.yaml](./yaml/rendering/Reflections_Probes.yaml) | Cubemap probes, captura, forward IBL |
| [Reflections_RT.yaml](./yaml/rendering/Reflections_RT.yaml) | Ray tracing HW (Ash), fallback BVH, denoise; historial wgpu |
| [Reflections_Diagnostics.yaml](./yaml/rendering/Reflections_Diagnostics.yaml) | Auditoría Ash con capa de validación + historial wgpu |
| [TAA_3D.yaml](./yaml/rendering/TAA_3D.yaml) | Anti-aliasing temporal: blend, historial ping-pong, formatos G-buffer, IPC |
| [MSAA_3D.yaml](./yaml/rendering/MSAA_3D.yaml) | MSAA forward 3D por tier, resolve a G-buffers 1×, IPC |
| [Shadows_3D.yaml](./yaml/rendering/Shadows_3D.yaml) | Shadow map único, tiers de resolución, IPC |
| [Model_LOD_3D.yaml](./yaml/rendering/Model_LOD_3D.yaml) | LOD de mallas GLB estáticas por distancia (vertex clustering, `set_model_lod`); anidado en el acordeón «Texture quality» |
| [Texture_Array_3D.yaml](./yaml/rendering/Texture_Array_3D.yaml) | Array de texturas compartido (1K) + array 4K bajo demanda: crecimiento 32→256, copia GPU 1:1, tope por tier (`select_mip_for_cap`), re-subida en caliente, presupuesto VRAM |

---

## yaml/gameplay/ — Entidades y gameplay

| Documento | Contenido |
|-----------|-----------|
| [Entities_Model_2D.yaml](./yaml/gameplay/Entities_Model_2D.yaml) | Tipos 2D, entidades, sprites |
| [Blueprints_Model_2D.yaml](./yaml/gameplay/Blueprints_Model_2D.yaml) | Blueprints 2D, quick build, snap, propagación, `.raisave` |
| [Entities_Model_3D.yaml](./yaml/gameplay/Entities_Model_3D.yaml) | Tipos 3D, entidades, modelos GLB/GLTF |
| [Blueprints_Model_3D.yaml](./yaml/gameplay/Blueprints_Model_3D.yaml) | Blueprints 3D, model_id, quick build, propagación, `.raisave` |
| [Entities_Model_3D_extras.yaml](./yaml/gameplay/Entities_Model_3D_extras.yaml) | Cámara play character, colisión por tipo, orientación GLB jugador |
| [Projectiles_3D.yaml](./yaml/gameplay/Projectiles_3D.yaml) | Proyectiles 3D: config, gravedad opcional, muzzle, hits/rebote, IPC/Rhai |
| [Projectiles_2D.yaml](./yaml/gameplay/Projectiles_2D.yaml) | Proyectiles 2D: config, gravedad, pierce/rebote por dureza, IPC/Rhai |
| [Physics_Model.yaml](./yaml/gameplay/Physics_Model.yaml) | Rapier 2D/3D, herramientas plano 3D, jugador shape cast |
| [Animation_Model.yaml](./yaml/gameplay/Animation_Model.yaml) | Sprite 2D, clips GLTF skinned, `play_animation`, blueprints |
| [Controls_Model.yaml](./yaml/gameplay/Controls_Model.yaml) | Bindings, control scripts Rhai |

---

## yaml/scripting/ — Scripting

| Documento | Contenido |
|-----------|-----------|
| [RHAI_API.yaml](./yaml/scripting/RHAI_API.yaml) | API scripting 2D/3D, idioma/locale y globales `tr`/`tr_n`/`tr_fmt` |
| [Programing_Model.yaml](./yaml/scripting/Programing_Model.yaml) | Programación visual (escena + entidad), nodos → Rhai |

---

## yaml/editor/ — Editor UI

| Documento | Contenido |
|-----------|-----------|
| [Editor_Modals.yaml](./yaml/editor/Editor_Modals.yaml) | Ventanas modales nativas winit (propiedades, blueprint, player UI, scripting) |
| [Editor_Native_Shell.yaml](./yaml/editor/Editor_Native_Shell.yaml) | Ventana nativa, foco, cursor en play, arranque y depuración |
| [Entity_Properties_Modal.yaml](./yaml/editor/Entity_Properties_Modal.yaml) | Modal propiedades entidad (transform, animaciones, texturas, blueprint) |
| [Sockets_3D.yaml](./yaml/editor/Sockets_3D.yaml) | Sockets en huesos skinned, vínculos objeto↔socket, modal Configuración de sockets |
| [Bone_Physics_3D.yaml](./yaml/editor/Bone_Physics_3D.yaml) | Física secundaria por hueso (jiggle), modal Editar física de huesos |
| [Entity_Textures.yaml](./yaml/editor/Entity_Textures.yaml) | Tier global de texturas (hot-apply async, slider de distancia retirado); LOD texturas embebidas GLB (diseño original, panel inexistente) |
| [Player_UI_Model.yaml](./yaml/editor/Player_UI_Model.yaml) | HUD jugador, `TextValue`, `cosmic-text`, fuentes y flujo «Usar en HUD» |

---

## yaml/plugins/ — Plugins

| Documento | Contenido |
|-----------|-----------|
| [Plugins_Model.yaml](./yaml/plugins/Plugins_Model.yaml) | Plugins descargables: RAI-AGENT y World Generator |

---

## yaml/mcp/ — MCP

| Documento | Contenido |
|-----------|-----------|
| [Engine_MCP.yaml](./yaml/mcp/Engine_MCP.yaml) | MCP server del editor/motor: endpoint loopback, discovery, bridge stdio y herramientas `rai_engine_*` |

---

## ai/ — Asistente IA

| Documento | Contenido |
|-----------|-----------|
| [AI_Assistant_Plugin.yaml](./ai/AI_Assistant_Plugin.yaml) | Asistente RAI-AGENT (OpenCode free, sandbox docs/ai, herramientas v2) |
| [AI_Assistant_Editor_Guide.en.prompt.txt](./ai/AI_Assistant_Editor_Guide.en.prompt.txt) | Contexto FAQ en inglés para el modelo (única guía; el asistente responde en el idioma en que escribe el usuario) |

---

## Motores (ARCHITECTURE en código)

- [`engine-2d/ARCHITECTURE.md`](../crates/engine-2d/src/engine2d/ARCHITECTURE.md)
- [`engine-3d/ARCHITECTURE.md`](../crates/engine-3d/ARCHITECTURE.md)
- [`plugin-api`](../crates/plugin-api/src/lib.rs) — ABI C y capacidad `worldgen`
- [`plugin-host`](../crates/plugin-host/src/lib.rs) — estado, instalación y carga de plugins
- [`editor/AGENTS.md`](../apps/editor/src/editor/AGENTS.md)
- [`worldgen/README.md`](../plugins/worldgen/README.md) — plugin World Generator (`rai_worldgen.dll` en Windows / `librai_worldgen.so` en Linux; biomas, engine). La publicación del artefacto Linux con su hash está pendiente.
