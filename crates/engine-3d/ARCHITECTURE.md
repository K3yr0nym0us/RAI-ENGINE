# Arquitectura del motor 3D (`engine3d`)

Este documento fija el contrato tecnico actual del motor 3D para que el codigo no siga siendo la unica fuente de verdad implicita. Las tareas de producto pendientes no viven en un checklist aparte: estan marcadas en el codigo (`pendiente`, `not ported`) y en las secciones `status: pendiente` de `docs/`.

**Índice** (lee solo la sección que necesites, búscala por su título): Terminologia (modo 3D y camara) · Relacion con el motor 2D · Decisiones de arquitectura · Ventana única (editor) · Politica GPU · Tiers de calidad gráfica (qué hace cada uno de verdad) · Ventana standalone · Archivos fuente de verdad · Mapa de modulos (Fase 6) · Soporte interno 3D (no es IPC del otro motor) · Modos de camara y render · Contratos operativos (3D) · Progressive scene load · Worldgen (plugin).

## Terminologia (modo 3D y camara)

- **Proyecto 3D**: tipo en manifest (`type: "3D"`). Al crearlo, el editor abre directo; no hay pantalla de «estilo de juego».
- **`gameStyle` en manifest**: **modo de cámara** 3D (`first-person`, `third-person`, …). El usuario lo elige en el acordeón **Camera** del editor.
- **`first-person`**: valor de `gameStyle` para el tipo de cámara «vista desde los ojos» (opción del select Camera).
- **Play character / vista play character**: jugador `[Player]` + IPC `set_play_character_view` / `play_character_view_changed`.

## Relacion con el motor 2D

- `rai_engine_3d` y `rai_engine_2d` son **binarios distintos** con runtimes distintos
  (`crates/engine-3d` y `crates/engine-2d`, crates independientes).
- El launcher nativo (`rai_engine_launcher`) lanza el editor y le entrega la ruta del proyecto; no hay canal de comandos del motor en TypeScript. El crate de utilidades es `rai-engine-core`.
- Contrato por motor: `crates/engine-3d/src/engine3d/ipc/` y `crates/engine-2d/src/engine2d/ipc.rs`; validación en Rust. Ver `docs/yaml/engine/IPC_Protocol.yaml`.
- **No se copia runtime entre motores**: cada motor conserva su pila (`config_3d/` vs
  `config_2d/`). Nuevas funciones 3D se implementan solo aqui.
- Herramientas de editor 2D (colliders dibujados, execution areas, escenarios sprite, fisica XY, etc.) **no aplican** a este binario y no deben documentarse como deuda de portado.
- Contrato del 2D: `../../engine-2d/src/engine2d/ARCHITECTURE.md`.

## Decisiones de arquitectura

- `rai-engine-core` es la base compartida por motores y editor; el renderer 3D vive en `crates/engine-3d`.
- `crates/engine-2d`, `crates/engine-3d` y `apps/editor` son crates separados. El 2D no compila ni enlaza el 3D, y el editor los hospeda in-process.
- Una sola ventana y un solo proceso: editor egui y motor in-process comparten
  `SharedGpu`, swapchain y command buffer; el viewport sale del `CentralPanel` y se
  eliminaron overlay, tracker Win32, `set_bounds` y el proceso 2D legacy. Las modales
  son ventanas winit independientes del editor.
- `core` conserva el IPC y las utilidades compartidas; no conoce al editor.

## Ventana única (editor)

- El editor activa `engine3d` + `engine2d`; `InProcessEngine` construye el motor del
  proyecto sobre el `SharedGpu` de la ventana y lo actualiza en el hilo del editor.
- El motor graba en el sub-rect del `CentralPanel` (`State::render_into`) y egui compone
  encima en el mismo command buffer.
- El input de winit se traduce al rect del viewport; los comandos emitidos por la UI se
  drenan a `handle_command` antes de actualizar el motor.
- El editor marca el ritmo con `world.target_fps`: solo `about_to_wait` pide el siguiente
  redraw. Un `request_redraw` desde `render` saltaba el `WaitUntil` y corría a la
  frecuencia del monitor (picos de 200 FPS).
- `forward_input` combina `egui_is_using_pointer()` y `layer_id_at()`: el `consumed`
  global de egui también es true sobre el viewport vacío, así que no se usa solo.
- Cierre: el launcher lanza el editor con `--confirm-exit`; al cerrar, el editor libera
  el cursor y abre su propia ventana winit (`modal_window.rs`) con la confirmación
  nativa (Guardar y salir / Salir sin guardar / Cancelar). La acción se aplica en el
  host: guardar usa `begin_save` + `exit_after_save`, salir descarta y cancelar
  reanuda. `exit_editor_now` sale sin esperar el `Drop` de Vulkan (~3 s en debug).
- En play 3D el cursor se oculta, se confina con `CursorGrabMode::Confined` y se
  restringe al sub-rect del viewport con `ClipCursor` (`engine3d/host.rs`); se recentra
  cada frame para el mouse-look. Al perder foco, ocultarse/minimizarse o abrir la modal
  de salida se liberan grab + clip y se muestra el cursor. Escape alterna el menú UI del juego en play (no sale); la salida de play es F2 en el editor.
- En modo embebido los motores ignoran `resize`/`set_vsync` sobre la ventana
  compartida: el tamaño lo fija el editor.
- No hay fallback por proceso ni overlay: el motor siempre vive en el editor.

Runtime 3D: camara orbital en editor, play con jugador `[Player]`, Rapier3D, mallas glTF/GLB. El tipo de cámara en play (`gameStyle`) se elige en el acordeón Camera.

## Politica GPU

- **2D y 3D**: Vulkan crudo con `ash`. El núcleo compartido (instancia, device, swapchain,
  `FrameTarget`, `GpuBuffer`/`GpuImage`) vive en `rai-engine-vulkan`.
- El crate 3D conserva su renderer en `src/engine3d/vulkan/` (G-buffer, MSAA, TAA, SSR, sondas y
  sombras) y `accel.rs` (BLAS/TLAS).
- Shaders: GLSL en `shaders/` (`raster/`, `rt/`, `bvh/`, `2d/`) compilados a SPIR-V
  por `build.rs` con `glslc` del Vulkan SDK. Son la única fuente: los `.wgsl` heredados del
  motor wgpu se borraron, y las variantes de pantalla del 2D viven en `shaders/2d/`.
- Ray tracing: se piden juntas `VK_KHR_ray_tracing_pipeline`,
  `VK_KHR_acceleration_structure` y `VK_KHR_deferred_host_operations`. Si falta alguna
  extensión o sus features, `hw_rt = false` y los reflejos usan el BVH por software
  (`src/engine3d/bvh.rs` + `shaders/bvh/trace.comp`).
- Fallo de inicializacion Vulkan → `EngineEvent::Error`; el editor muestra `EngineGpuErrorOverlay`.

## Tiers de calidad gráfica (qué hace cada uno de verdad)

Cada tier se aplica en `vulkan::FrameRenderer`; los valores pedidos se recortan a lo que admite
el adaptador, y el recorte se registra en el log (nada de números que no afectan al render).

- **Sombras** (`set_shadow_tier`): CSM con array D32_SFLOAT de hasta 4 capas. El tier fija
  cascadas y lado por capa (Off 0/1 px, Low 2/1024, Medium 3/1024, High 4/2048, Ultra 4/2048;
  Ultra además x1.45 de alcance). `State::build_shadow_cascades` reparte el frustum con
  `config_3d/shadow_cascades` y vuelca matrices, cortes, extent y parámetros en los campos
  `cascade_*` del final de `SceneUniforms`; `light_view_proj` sigue siendo la cascada 0 y las
  matrices de cada capa llegan al pase de sombras por push constants. `record()` reasigna el
  array cuando cambia el lado (`Targets::recreate_shadow` devuelve el mapa viejo). El command
  buffer ya está grabando y el editor pone `RAI_VK_SYNC_FRAMES=0`, así que hay que
  `device_wait_idle`, reescribir los descriptor sets y soltar el `GpuImage` después; el volumen
  3D del mismo tier se reasigna antes del sim de partículas. Recortado a
  `max_image_dimension2_d`, y si la asignación falla baja a la mitad en vez de abortar cada
  frame. El PCF convierte el radio en metros a texeles de la capa elegida y desvanece la
  costura con `cascade_fade`. El intento anterior y su causa raíz (muestreo `vec4` del array y
  matriz por push constants en vez de `cmd_update_buffer`) están documentados en
  `docs/yaml/rendering/Shadows_3D.yaml` (`csm_attempt`).
- **MSAA** (`set_msaa_tier`): Low 1× (por defecto, sin multisampling), Medium 2×, High 4×,
  Ultra 8×, recortado por `SharedGpu::max_gbuffer_samples` (intersección de
  `framebufferColorSampleCounts` y `framebufferDepthSampleCounts`). El G-buffer de pantalla sigue
  una máscara (`GbufferMask`): Color siempre; Normal+Albedo+World si SSR o RT; Velocity si TAA.
  `colorAttachmentCount` permanece en 5 (`location` 0..4); las ranuras apagadas usan
  `vk::Format::UNDEFINED` y `VkRenderingAttachmentInfo` por defecto (view nulo, layout UNDEFINED,
  resolve NONE). Con >1× se crean copias multisampleadas **solo de los adjuntos activos** y se
  resuelven (`resolveMode = AVERAGE`) sobre las imágenes 1×. El fondo trazado **no se copia** al
  adjunto multisampleado (`vkCmdCopyImage` exige las mismas muestras en origen y destino,
  VUID-vkCmdCopyImage-srcImage-00136): se dibuja un quad full-screen con `sky.frag`, sin prueba ni
  escritura de profundidad. La profundidad multisampleada se descarta y `targets.depth` se rellena
  con un segundo pase a 1× con `depth_only.frag`. Tras un resize hay que recrear el G-buffer MSAA
  (`ensure_ms`). Las sondas asignan solo Color+depth (1× y MS); sus pipelines viven en la caché
  `(GbufferMask, samples)` fuera de `pipe_handles`. Dummy 1×1 (RGBA8 / RGBA16F / RG16F) rellenan
  descriptores de ranuras apagadas. Al cambiar la máscara: `device_wait_idle`, recrear adjuntos,
  reescribir sets y soltar las imágenes viejas; si se enciende Velocity se llama
  `reset_taa_history()` y el adjunto nuevo se limpia con `LOAD_OP_CLEAR`.
- **Reflejos** (`set_reflection_mode`): `Off` (por defecto) deja solo el forward+TAA. `SSR` y `RT`
  son mutuamente excluyentes: SSR reconstruye posición, refleja el vector de vista y marcha en
  espacio de pantalla con profundidad lineal/grosor; RT conserva su trazado HW/BVH y sus rebotes.
  Ambos pasan por denoise/composite/TAA, pero los shaders seleccionan la rama por modo explícito
  para que las mejoras SSR no alteren RT. `depth_plane.z` codifica 0 Off / 1 SSR / 2 RT.
- **Sondas de reflejo**: un `texture_cube_array` con 6 caras por ranura
  (`probe_registry::MAX_PROBES` = 8, caras de `PROBE_FACE_SIZE` px). `capture_probe` escribe en
  la capa `slot * 6 + cara`, así varias sondas conviven (antes todas pisaban las caras 0..5 y
  la última del frame ganaba). Cada instancia lleva su ranura en `InstanceData.tex_layer_pad[2]`
  → `v_tex.z`, elegida en CPU por `probe_registry::select_probe_slot` según el radio de
  influencia (`scale.x * 0.5`); `-1` = fuera de todo volumen → el shader cae al cielo
  procedural. Si cambia el conjunto de sondas se encola un catch-up de una sonda por frame
  (no 6×N pases en el mismo command buffer) y luego una sonda cada ~30 frames. En SSR las sondas
  y el especular directo se conservan como fallback de los misses; en RT se mantiene la
  supresión histórica para evitar doble aporte.
- **Geometría trazable skinned**: las entidades animadas entran en **ambos** caminos, BVH por
  software y TLAS de hardware. Sus triángulos se deforman en CPU con el mismo palette que usa
  `skinned.vert` (`model * (Σ pesos·palette[joint]·posición)`) y se cachean, refrescándose cada
  `SKINNED_TRACE_REFRESH_FRAMES` (4) frames y con un tope de `SKINNED_TRACE_MAX_TRIANGLES`
  (24 000): rehacer el BVH cada frame con un personaje animado cuesta más de lo que un reflejo
  agradece. El hash de la escena cacheada incluye el tick del refresco.
  Para el TLAS se sube además un buffer de sólo posiciones ya poseadas (`create_trace_vertex_buffer`,
  12 bytes por vértice, mismo orden de vértices que el VBO skinned, así se reutiliza su índice) y
  `refresh_skinned_rt_geometry` arma una `RtBatch` por entidad y pieza, con clave
  `(gpu_mesh_idx) | (1 << 63)` para no colisionar con las mallas estáticas; el BLAS sólo se
  reconstruye en el frame en que cambió la pose. Las poses las calcula el mismo bucle que alimenta
  el BVH, así que HW y SW trazan exactamente la misma silueta.
- **Vista de debug** (`set_reflection_debug_view`): `final`, `ssr_debug` y `rt_debug`.
  `ssr_debug` presenta `targets.ssr` en crudo; `rt_debug` presenta `targets.reflection` en crudo.
  Ambas saltan composite/TAA para separar un artefacto del marchado/trazado de uno de la
  composición. Los nombres de la era wgpu (`trace_strength`, `probe_layers`, `metallic`) ya no
  existen: cayeron con `src/engine3d/reflections/`.

## Ventana standalone

- Los binarios `rai_engine_2d` / `rai_engine_3d` abren su propia ventana winit de debug.
- Ya no existe `--overlay`, tracker Win32 ni `set_bounds`; el editor es la única ruta integrada.

## Archivos fuente de verdad

- `core/src/backend_policy.rs`: política de backend del motor (siempre Vulkan).
- `src/engine3d/host.rs`: bucle winit, input, gizmo y play (cámara play character); también el host standalone de debug.
- `src/engine3d/engine.rs` + `src/engine3d/engine/mod.rs`: `State` (GPU Ash, ECS, caches, undo/redo, scripting).
- `src/engine3d/engine/init.rs`: `SharedGpu::new` (Ash), texture array y `FrameRenderer::new`.
- `src/engine3d/vulkan/`: `FrameRenderer` (sombras, forward, TAA, SSR, denoise, reflejos RT/BVH,
  gizmo y HUD) y `accel.rs` (BLAS/TLAS). El contexto y la swapchain viven en
  `rai-engine-vulkan`.
- `src/engine3d/bvh.rs`: BVH binario en CPU y layouts GPU del fallback por software.
- `src/engine3d/engine/commands/`: IPC y mutaciones de estado, por dominio.
- `src/engine3d/engine/render/`: mundo 3D, batches estáticos y skinned, escena RT cacheada
  (instancias/materiales/BVH), overlays gizmo, HUD y `FrameInput`.
- `src/engine3d/engine/tick.rs`: delta time, metricas, fade del hint Esc.
- `src/engine3d/config_3d/mod.rs`: picking, raycast, gizmo, modelos, pantalla.
- `src/engine3d/config_3d/camera_3d.rs`: camara orbital y uniforms.
- `src/engine3d/config_3d/character_anchor.rs`: pies ↔ centro del personaje jugable.
- `src/engine3d/config_3d/play_character.rs`: entidad `[Player]`, spawn y cuerpo placeholder.
- `src/engine3d/config_3d/editor_viewport_controls.rs`: navegación orbital, arrastre/gizmo.
- `src/engine3d/config_3d/editor_fly.rs`: navegación libre del viewport de edición (RMB mirar, WASD volar).
- `src/engine3d/config_3d/fps_camera.rs`: vista play character acoplada, IPC `play_character_view_changed`.
- `src/engine3d/config_3d/play_controller.rs`: movimiento en play (cápsula cinemática).
- `src/engine3d/config_3d/player_ui/`: editor HUD del jugador (pantallas, texto, botones, imágenes, objetos poligonales, undo).
- `src/engine3d/config_3d/mesh_3d.rs`: glTF/GLB, normalizacion, `forward_xz`.
- `src/engine3d/config_3d/physics_3d.rs`: Rapier3D y shape cast del jugador.
- `src/engine3d/config_3d/plane_tools.rs`: herramientas de muro invisible (colisionador) y trigger 3D (quad delgado, ghost, Q/E, colocación).
- `src/engine3d/config_3d/execution_areas_3d.rs`: detección de triggers en play (OBB + cápsula jugador, `on_trigger_enter`, IPC).
- `src/engine3d/config_3d/world_bounds.rs`: limites y culling AABB.
- `src/engine3d/config_base.rs`: `setup_default_3d_scene`, `reset_runtime_scene_3d`.
- `src/engine3d/ecs.rs`: `Transform`, `MeshComponent`, marcadores.
- `src/engine3d/ipc/`: comandos y eventos JSON (`types` y `events`).

Soporte: `mesh.rs`, `gizmo.rs`, `texture.rs`, `scripting.rs`, `build.rs` y `shaders/`.

## Mapa de modulos (Fase 6)

Los ficheros grandes se dividieron por funcionalidad. Para un cambio concreto se abre el
submodulo, no el arbol completo:

| Modulo | Contenido |
|---|---|
| `src/engine3d/vulkan/frame/` | `mod` (FrameRenderer/record), `gbuffer` (`GbufferMask` y caché de pipelines), `targets`, `forward`, `present`, `rt`, `reflections`, `shadow`, `commands`, `layouts`, `pipelines` |
| `src/engine3d/engine/commands/` | `system`, `scenes`, `entities`, `assets`, `graphics`, `world`, `player_ui`, `animation`, `scripts`, `sockets` |
| `src/engine3d/engine/load_proyect/` | `schema`, `manifest`, `paths`, `restore`, `scene`, `events`, `snapshot` |
| `src/engine3d/config_3d/model_asset/` | `types`, `material`, `import`, `asset`, `animation`, `skeleton`, `play` |
| `src/engine3d/config_3d/static_model_cache/` | `types`, `registry`, `preload`, `spawn` |
| `src/engine3d/config_3d/` (raíz) | `mod.rs` (declaraciones), `helpers`, `model_ops`, `picking`, `gizmo_drag` |
| `src/engine3d/engine/render/` | `mod` (frame), `batches`, `rt`, `skinned`, `frustum` |
| `src/engine3d/ipc/` | `types` (payloads), `events` (EngineEvent y transporte) |
| `crates/vulkan/src/gpu/` | `context`, `swapchain`, `memory`, `frame` |
| `core/src/player_ui/text_input/` (crate `core`) | `mod` (macro `impl_player_ui_text_input!`), `methods/{state,edit,drag,emit}` (sub-macros `__rai_player_ui_text_*!`) |
| `src/engine2d/` | `host`, `engine/` (estado, IPC, fisica), `config_2d/` (escena y player UI), `vulkan/` (renderer Ash), `ipc.rs`, `texture.rs` |

Cada `mod.rs` reexporta las rutas publicas anteriores (`load_proyect::SavedScene`,
`model_asset::MAX_JOINTS`, `commands::handle_command`, etc.), asi que el resto del
codigo no cambia. Las reglas de cada split:

- Un fichero = una responsabilidad (pase, dominio de comandos, fase de carga).
- Los helpers compartidos viven en el `mod.rs` de su grupo o en un submodulo comun.
- El dispatcher de comandos pasa el `EngineCommand` de dominio en dominio; cada
  dominio devuelve `None` si lo atendio o `Some(cmd)` si no era suyo.

## Soporte interno 3D (no es IPC del otro motor)

`src/engine3d/config_compat/` agrupa tipos de herramientas del editor 3D (`ActiveTool`, `GridConfig`) y utilidades de quick-build/plane tools. **No** es un submotor 2D ni un lugar para stubs de comandos IPC ajenos; esos comandos ya no existen en `ipc/` 3D.

- Implementacion 3D nueva → `config_3d/` o `engine/`.
- No reintroducir variantes 2D en el enum IPC 3D “por compatibilidad”.

`src/engine3d/config_shared.rs` reexporta utilidades de `core`.

## Modos de camara y render

- **Editor 3D**: solo `Camera` orbital + viewport desacoplado del jugador; gizmo y frustum de cámara play character con `preview_playing == false`. No hay modo cámara 2D en este binario.
  - Navegación (toda en `!preview_playing` y fuera del editor de HUD): **RMB + arrastre** mira alrededor del ojo (`editor_fly_look`), **W/A/S/D** vuela, **Space/C** suben y bajan, **Shift** acelera (×3); **MMB** órbita, **Shift+MMB** paneo, **Ctrl+MMB** dolly, **rueda** zoom, **Numpad.** encuadra la selección.
  - La cámara del editor es orbital, así que "mirar" no es solo cambiar yaw/pitch: hay que girar manteniendo el ojo fijo y recolocar el pivote (`pivote = ojo − back·distancia`). Ver `config_3d/editor_fly.rs`.
  - El editor es dueño del foco de la ventana winit; no hay ventana overlay ni `WS_EX_NOACTIVATE`. El modo standalone usa su propia ventana y conserva el foco normal.
- **Play 3D**: `preview_playing`, vista desde acordeón Camera; mesh del jugador visible; capsula cinematica en `play_controller.rs`.
- **HUD play** (crosshair, Esc): NDC + `hud_scene_bind_group` (identidad). PNG de pantalla **solo** vía `screen_hud_image` + `screen_hud_pipeline` (no `TextureArray`).
- **HUD Player UI** (autoría + play): pantallas con elementos en NDC (`config_3d/player_ui/`); en play se muestra la pantalla activa; en edición UI la cámara del jugador sin `preview_playing`.

## Contratos operativos (3D)

### Personaje jugable (`[Player]`)

- `Transform` = centro del cuerpo; pies via `PLAY_CHARACTER_BODY_HEIGHT`.
- **Editor 3D (sin play)**: viewport orbital en `editor_orbit_target` + `editor_viewport_*`; `SetTransform` del jugador **no** mueve ese viewport (`body_rotation_only` / `apply_play_character_transform_editor`). Rotación o escala recalculan centro desde pies fijos.
- **Play 3D**: `camera.target` = pies; cuerpo y cámara acoplados vía `set_play_character_feet_position` / mouse look.
- **Carga de proyecto 3D** (`restoring_save_manifest`): mesh sin escala 1.7 m; `place_play_character_at_world_feet` usa bounds skinned (bind pose) y la misma fórmula que `align_*` (`position = pies − feet_world_offset`); cápsula/cámara usan pies del manifest; `player.position` en el manifiesto = pies.
- `replace_entity_model` (editor / cambio de modelo en vivo): actualizar `play_character_mesh_forward_xz`, escala 1.7 m, `sync_player_rotation_from_look()`. Con `restoring_save_manifest` el jugador omite ese pipeline.
- Yaw: mantener alineadas `look_xz_from_mesh_yaw` y `mesh_yaw_from_camera_and_forward` con `glam::Quat::from_rotation_y`.

#### Vista play character autoritativa (IPC)

El editor **no** debe derivar centro de cuerpo, quaterniones ni forward de malla. Solo envia intencion y refleja lo que el motor confirma.

| Direccion | JSON (`snake_case`) | Responsabilidad |
|-----------|---------------------|-----------------|
| Editor → motor | `set_play_character_view` | Pies, `yaw`, `pitch`; opcional `fov_y`, `frustum_distance`. Aplica camara + cuerpo y emite evento. |
| Motor → Editor | `play_character_view_changed` | Estado confirmado: pies, orientacion de camara, FOV/frustum, `body_center`, `body_rotation`, `body_scale`, `player_id`. |

Implementacion: `apply_play_character_view()` / `emit_play_character_view_changed()` en `config_3d/fps_camera.rs`; handler en `engine/commands/`.

El motor emite `play_character_view_changed` tras, entre otros:

- `set_play_character_view` (y spawn),
- `set_transform` del personaje jugable,
- salir de play (`set_preview_playing` false),
- `set_camera_fov` / `set_play_editor_frustum_distance` con personaje activo,
- `replace_entity_model` del jugador.

El editor **no** arma `playerTransform` del manifiesto desde refs locales: lo incluye el snapshot (`export_save_snapshot`). La vista en editor sigue `play_character_view_changed` (`position` = pies).

#### Persistencia de escena (manifiesto)

| Direccion | JSON | Rol |
|-----------|------|-----|
| Editor → motor | `export_save_snapshot` | El motor serializa mundo, entidades, jugador FP, camara, almacenes de assets y scripts. |
| Motor → Editor | `save_snapshot_ready` | Payload `scene` listo para el manifiesto (el editor escribe el proyecto). |

Registro de rutas/tipos: `entity_save_meta` + actualizacion en spawn/load/replace. El editor solo fusiona escenas inactivas, blueprints, idioma y `blueprint_id` por entidad.

### Scripting

- `update_scripts()` solo ejecuta el tick Rhai de entidades cuando `preview_playing` es true. Los control scripts (`on_press` / `on_keep`) ya estaban acotados a play.
- Callbacks Rhai usan **invoke pattern** en `crates/core/src/scripting/script_engine.rs` (mismo contrato que 2D).
- **Triggers 3D:** `on_trigger_enter(trigger, actor)` en execution areas planas; detección en `execution_areas_3d.rs`.
- **Control scripts play character:** tras ejecutar el script del binding, `engine/scripts.rs` auto-inyecta `fp_press_key` con la tecla del binding cuando el script no lo hace. Scripts típicos: solo `fp_set_walk_speed`, `fp_set_sprint_multiplier`, `fp_jump`.
- **Animaciones por control:** los scripts piden clips con `request_animation*`; `config_3d/player_animation.rs` elige por prioridad al final de `update_scripts`.
- Referencia: [`docs/yaml/scripting/RHAI_API.yaml`](../../../../docs/yaml/scripting/RHAI_API.yaml).

### Fisica

- Objetos: Rapier3D (`set_entity_physics`, sync con `Transform` al editar y al usar gizmo).
- Muros invisibles 3D (`[Colisionador]`): caja Rapier orientada al yaw del plano (`set_entity_physics_oriented`, `sync_plane_wall_physics`); colisión en play, ocultos salvo `debug_mode`.
- Jugador en play: shape cast (`move_character_capsule_at_feet`); sin rigid body Rapier en el mesh visual del player.
- En play, `physics.step` sincroniza cuerpos dynamic con ECS; el id del jugador play character se excluye de ese sync.

### Herramientas plano 3D (colisionador / trigger)

Herramientas del acordeón **Tools** en proyectos 3D (no son el dibujo por puntos del 2D).

| Aspecto | Comportamiento |
|---------|----------------|
| Toggle | `set_active_tool` → ghost semitransparente en el motor; click en viewport coloca **una** vez y desactiva la herramienta. |
| Rotación | **Q / E** en el motor (polling OS + swallow winit); yaw persistido en `Transform.rotation`. |
| Colisionador | Marcador `[Colisionador]`; Rapier static orientado; invisible en play (salvo debug). |
| Trigger | Marcador `[ExecutionArea]`; sin física; invisible en play; scripts/nodos vía Rhai. |
| Foco | El motor vive en la ventana del editor; al colocar la herramienta se devuelve el foco al viewport winit. |
| Manifiesto | Posición, escala y **rotación** (quaternion) en snapshot; restauración vía `restore_*_plane_from_save` + `apply_entity_restore`. |
| Render | `render_kind = 0.25`: iluminación normal, sin recibir ni proyectar sombras (excluidos del shadow pass). |
| Play | `update_execution_areas_3d` en tick; eventos `trigger_entered` / `trigger_exited`; panel del editor `[trigger]` con `has_attached_script`. |

Implementación de UI: `apps/editor`.

### Ghost de colocación 3D (Crear entidad / Quick Build)

- `load_quick_build_ghost_3d` crea una entidad `__qb_ghost__` fuera de pantalla solo para el transform del cursor; el dibujo lo hace `build_tool_ghost_overlay`.
- El ghost se dibuja en el pase blend con `RENDER_KIND_GHOST` (`flag_pad.z = 5`): alpha uniforme de `GHOST_ALPHA`, sin Fresnel de cristal y sin descartes por el alpha de la textura. Así las tarjetas con máscara (pelo, vegetación) no desaparecen.
- Las mallas del modelo se ordenan de cerca a lejos antes de dibujarse: el pase blend escribe profundidad y evita acumular capas (parches opacos) en modelos multiparte/skinned.
- El array de albedo (estándar, principal del tier o intermedio de 2K) se decide por pieza con las marcas de capa (`HI_RES_LAYER_TAG`/`MID_RES_LAYER_TAG`), tanto en el ghost como en el pase skinned.
- La entidad final NO hereda la transparencia del ghost. El caché GPU de importación conserva `roughness/metallic/ior` del glTF/FBX; `instance_visual_alpha` solo recupera opacidad perdida de vidrio/agua cuando `ior > 1.01 && roughness <= 0.05`. Un `ior` dieléctrico normal (1.5) no vuelve translúcida la entidad.
- `replace_entity_model` no toca `SurfacePbr`, por eso reemplazar no mostraba el bug.

### Modelos estáticos multiparte

- `spawn_cached_model_entity_at` es la vía común de «Crear entidad», restauración del proyecto, undo/redo y worldgen. `MeshComponent` guarda la pieza 0 (picking/compatibilidad) y `StaticModelParts` lista todas las piezas.
- `append_static_model_part_batches` dibuja las piezas 1..N con el mismo transform, agrupadas por malla/capa/sonda para no multiplicar draw calls en el scatter. Sombra, probes y RT usan los mismos lotes.
- `cached_model_bounds` une el AABB de todas las piezas; se usa para culling, picking y centro visual al instanciar. Un GLB con tronco + hojas se ve completo como **una** entidad.
- Los modelos skinned no usan `StaticModelParts`: los dibuja el pase de animación con todas sus piezas.
- La **física estática** no usa el AABB visual: `ground_collision_bounds` guarda por modelo una huella XZ de los vértices cercanos a la base (15 % de altura, 0.25–2 m) con la altura completa. Un árbol colisiona por el tronco y no con un muro desde la copa hasta el suelo. Los cuerpos dinámicos conservan el AABB visual.

### Variantes dentro de un archivo

- `analyze_model_file` (GLB/GLTF estático) devuelve piezas con nombre, material, triángulos y AABB, y propone grupos: los nodos que parecen troncos/bases (apoyan en la base, ocupan ≥45 % de la altura y son más estrechos que el conjunto) actúan como anclas; el resto se asigna al ancla más cercana por centro. Sin anclas se agrupa por proximidad de AABB.
- El editor muestra la modal `model_split_modal` solo si hay más de un grupo: nombre y categoría por variante, unir todo o una variante por pieza.
- `load_model_asset` acepta `groups`; `start_split_import` lee el archivo una vez y hornea un `.raiasset` por grupo. Las variantes se registran con una clave sintética `<archivo>#v<hash>` (estable por conjunto de piezas) para poder reimportarlas y resolverlas como modelos normales.
- GLB/GLTF skinned/animados y FBX se importan enteros: partir un esqueleto/clip no es seguro.

### IPC

- Comandos del protocolo compartido que solo aplican al binario 2D: stub o `warn` en este crate (`config_compat`).
- Proyectos 3D en el editor no deben depender de variantes solo 2D.

### Assets

- El hint «Esc para salir / Esc to exit» ya no es un PNG: lo pinta el editor egui en `ui/frame.rs` con el mismo sistema de mensajes flotantes que los hints de colocación y navegación.

### Render HUD

- Overlays en play (crosshair, HUD del jugador) usan `hud_quad_mesh`, `screen_hud_atlas` y `screen_hud_pipeline`; no reutilizar `texture_array` ni el mesh del suelo para PNG de UI.

### Player UI HUD (editor y play)

Sistema de **pantallas HUD** para el jugador en proyectos **3D** (cámara play character). Clave de almacenamiento `scope:screen_id` (p. ej. `player:<uuid>`). El editor edita vía acordeón **UI del jugador**; el motor es autoritativo en geometría NDC, capas y persistencia.

| Modo | Comportamiento |
|------|----------------|
| **Edición UI** | `set_player_ui_edit_mode` activo: vista FPS del jugador, cuadrícula NDC, picking solo sobre HUD (el mundo 3D no recibe hover/selección). |
| **Play** | `preview_playing` + pantalla activa (`sync_player_ui_screens` / `set_active_player_ui_screen`): dibuja texto, botones, imágenes y relleno de polígonos. |

**Tipos de elemento** (orden por `z_index` en `hud_layers.rs`):

| Tipo | Módulo | Notas |
|------|--------|--------|
| Texto | `text_input.rs`, `text_render.rs` | Cajas con fuente TTF; doble clic para editar inline. |
| Botón | `button.rs`, `button_render.rs` | Forma, color, textura HUD opcional. |
| Imagen | `image.rs`, `image_render.rs` | Asset de biblioteca HUD (`load_hud_image`). |
| Objeto | `object.rs` | Polígono por clicks (≥3 vértices); cerrar clicando cerca del primer punto; preview con cruz en cursor y segmentos; relleno en play y edición. |

**Dibujo de objetos:** `set_player_ui_object_draw` → clicks en viewport → `player_ui_object_added` / `player_ui_object_draw_ended`; overlay con `gizmo_pipeline` (`draw_player_ui_object_draw_overlay`). Ctrl+grid: snap al colocar y al mover.

**Undo/redo (Ctrl+Z / Ctrl+Y):** snapshots de la pantalla en edición (`hud_undo.rs`, `UndoAction::RestorePlayerUiHud`). Se registra antes de cada punto de polígono, alta/baja de elementos, props (`set_player_ui_hud_element_props`) e inicio de arrastre/resize.

**IPC relevante (ver `ipc/`):**

| Comando | Rol |
|---------|-----|
| `set_player_ui_edit_mode` | Entrar/salir edición de una pantalla (`scope`, `screen_id`). |
| `add_player_ui_text_box` / `remove_player_ui_text_box` | Texto. |
| `add_player_ui_button` / `remove_player_ui_button` | Botón. |
| `add_player_ui_image` / `remove_player_ui_image` | Imagen. |
| `set_player_ui_object_draw` / `remove_player_ui_object` | Dibujo y borrado de objetos. |
| `set_player_ui_hud_element_props` | `locked`, `z_index` (`text` \| `button` \| `image` \| `object`). |
| `sync_player_ui_screens` / `set_active_player_ui_screen` | Catálogo y pantalla activa en play. |

Lista unificada al editor: evento `player_ui_text_boxes_list` (texto, botones, imágenes y objetos de la pantalla en edición).

**Persistencia (manifiesto):** `export_save_snapshot` incluye `player_ui_text_boxes`, `player_ui_buttons`, `player_ui_images`, `player_ui_objects` y `playerUiScreens`; restauración en `load_proyect/`.

**Scripting:** `set_active_player_ui`, `set_active_player_ui_by_name`, `clear_active_player_ui` (`scripting.rs`).

## Progressive scene load

`engine/scene_stream/` (rules in `plan.rs`, classification in `load_proyect/urgency.rs`):

- Before the first frame: settings, lights, camera, player, primitives, colliders, merged meshes and every model entity that moves, has behaviour or links, has an unknown size, or whose surface is within `NEAR_RADIUS` of the player or camera.
- The other model entities and worldgen blueprint placements stream in nearest to the camera first: `.raiasset` decode on threads, instantiation and GPU upload under a per-frame budget.
- While the stream runs, host commands outside `runs_while_streaming` are queued, so save, undo, listing and edits only ever see the whole world. `project_loaded_*` and load-complete events are emitted when it ends. A project load cancels it.
- A built game enters play when the near ring and the terrain under the player exist; with scripts or moving entities it waits for the whole world.
- Level changes made during play stay synchronous.

## Worldgen (plugin)

La biblioteca se carga a través de `rai-plugin-host` y su contrato vive en
`rai-plugin-api`. `wg_world_create`, scan (`wg_chunk_status`) y meshing (`wg_mesh_chunk` /
`wg_chunk_textures`) corren en el hilo `rai-worldgen`. `State::update` drena CPU,
sube mallas a GPU (mínimo `CHUNKS_PER_FRAME`, más mientras quede
`CHUNK_UPLOAD_BUDGET`) y coloca instancias de scatter, cercanas a la cámara
primero (mínimo `PLACEMENTS_PER_FRAME`, más mientras quede `PLACEMENT_BUDGET`).
El editor pide la importación de los modelos de scatter al empezar a generar. La DLL no se usa en paralelo: un generate nuevo cancela el
job anterior y el engine espera `Cancelled`/`Finished` antes de `world_free` /
scatter. `world_gen_set_config` solo guarda el JSON; el handle se crea en el worker.
