# Calidad Rust (engine)

Gate estricto para el workspace Cargo en `./`.

Crates: `rai-engine-core`, `rai-engine-vulkan`, `rai-engine-ui`, `rai-plugin-api`, `rai-plugin-host`, `rai-engine-2d`, `rai-engine-3d`, `rai-editor`, `rai-launcher` y `rai-worldgen`.

Los perfiles están separados a propósito: debug → `target-debug`, release → `target-release`, check/test/CI → `target-ci`. No compiles en `target`. Define el target antes de los comandos:

```bash
export CARGO_TARGET_DIR=target-ci       # Linux/macOS
export CARGO_INCREMENTAL=0              # Linux/macOS
$env:CARGO_TARGET_DIR = "target-ci"     # Windows PowerShell
$env:CARGO_INCREMENTAL = "0"             # Windows PowerShell
```

## Comandos

| Comando | Qué hace |
|---------|----------|
| `cargo fmt --manifest-path Cargo.toml --all -- --check` | Comprueba rustfmt |
| `cargo fmt --manifest-path Cargo.toml --all` | Aplica rustfmt |
| `cargo check --manifest-path Cargo.toml -p <crate> --all-targets` | Chequeo de tipos del crate tocado |
| `cargo clippy --manifest-path Cargo.toml -p <crate> --all-targets --all-features -- -D warnings` | Clippy con `-D warnings` del crate tocado |
| `cargo test --manifest-path Cargo.toml -p <crate>` | Tests del crate tocado |
| `cargo audit --file Cargo.lock` | Auditoría (requiere `cargo install cargo-audit --locked`) |

## Alcance

Por cambio: `fmt` + `check`/`clippy`/`test` **solo del crate tocado**. Un cambio en un
crate compartido (`rai-engine-core`, `rai-engine-vulkan`, `rai-plugin-api`) arrastra
además sus dependientes.

Gate completo, **solo para cambios grandes** (binarios, features de Cargo, pipeline de
shaders) y antes de empaquetar o publicar:

| Comando | Qué hace |
|---------|----------|
| `cargo check --manifest-path Cargo.toml --workspace --all-targets` | Chequeo de tipos del workspace |
| `cargo clippy --manifest-path Cargo.toml --workspace --all-targets --all-features -- -D warnings` | Clippy del workspace |
| `cargo test --manifest-path Cargo.toml --workspace --all-features` | Tests del workspace |
| `bash scripts/rust-feature-suite.sh` | fmt + clippy/test/build de los binarios reales (2D, 3D, editor, launcher, worldgen) |

La suite completa tarda mucho: no es el bucle de cada cambio.

Config: `./rustfmt.toml`, `./clippy.toml`, lints en `Cargo.toml` del workspace.

## Clippy

Warnings = errores. No uses `#[allow(...)]` para ocultar problemas sin justificación técnica real.

## Cargo audit

Integrado en CI. Instala la herramienta una vez:

```bash
cargo install cargo-audit --locked
```

`cargo audit` reporta vulnerabilidades (falla) y avisos unmaintained/unsound (warning; no bloquean por defecto).

## Unsafe, FFI y soundness

- Ninguna `fn`/`Drop` segura puede ocultar una precondición que permita UB desde
  código seguro; `unsafe` solo cuando sea necesario, con invariantes en
  `# Safety` o comentario.
- Validar entrada no confiable antes de crear slices crudos: punteros no
  nulos/alineados, aritmética `checked_*`, topes razonables, recuentos de
  índices.
- Mantener la librería (DLL/`.so`) viva mientras existan fn pointers, handles o
  workers: unir/quiescear el worker antes de `world_free`/descarga; nunca
  descargar con una llamada FFI colgada aunque la UI se bloquee.
- Sin unwinding a través de `extern "C"`: `catch_unwind` en el límite. Los
  callbacks de plugin son síncronos durante la llamada. Salidas FFI liberadas
  exactamente una vez con guard; `PluginStr` acotado y copiado inmediatamente.
- Miri para `unsafe` puro de CPU cuando sea factible; tests unitarios de
  helpers puros; `cargo audit` para dependencias.

## GPU/Vulkan: retiro diferido y sincronizacion

- `GpuBuffer`/`GpuImage::drop` encolan en la retirement queue de `SharedGpu`
  (`crates/vulkan/src/gpu/retire.rs`). No añadir `destroy_*` ni
  `allocator.free` directos sobre handles que puedan estar referenciados por
  command buffers en vuelo; usar retiro/idle y flush antes de `GpuInner::drop`.
- Handles crudos no-buffer (pipelines, descriptor sets, acceleration
  structures, swapchain/surface, command pools) siguen exigiendo lifetime y
  sincronía explícitos. `Accel::Drop` espera idle; destruir solo tras espera o
  retiro seguro.
- `FRAMES_IN_FLIGHT = 2`: `begin_frame` espera solo el fence del slot actual.
  Buffers/descriptors mutados por frame deben ser por slot; nunca reescribir
  los descriptor sets de todos los slots con otro frame/thumbnail pendiente
  (usar `device_wait_idle` en transiciones raras o rebind por slot).
  `RAI_VK_SYNC_FRAMES=1` es solo diagnóstico.
- Escrituras CPU sobre memoria mapeada compartida (mallas dinámicas,
  gizmo/HUD/arrays de texturas, pose skinned, buffers RT) requieren sync
  explícita o buffers por slot; transiciones raras target/RT/SSR/MSAA/descriptor/
  tier esperan idle.
- Caches acotadas: sin mapas/caches GPU ilimitados; liberar con slots estables
  (mallas skinned/estáticas, eviction BLAS a 120 frames RT/identidad geométrica,
  poda de gbuffer pipe cache, thumbnail sets) y limpiar en reset/unbind de
  escena.
- Ventana: `window: Arc<Window>` último campo en structs dueños de GPU
  (`State` 3D/2D, `EditorWindow`, `LauncherWindow`, `ModalWindow`) para que la
  ventana nativa sobreviva a los drops de surface/swapchain/device.

## Recursos, entradas no confiables y limites

- `.raiasset`: LZ4 acotado por `MAX_DECOMPRESSED_CHUNK_BYTES = 64 MiB`, prefijo
  y ratio validados, `lz4_flex::decompress_into`, offsets/tamaños `checked_*`.
- Imágenes: usar `assets::image_decode` con `MAX_IMAGE_SIDE = 16_384` y
  `MAX_IMAGE_ALLOC_BYTES = 512 MiB` (`decode_image_reader/bytes/file`); los
  decodificadores nuevos deben aplicar `decode_limits()`.
- Rhai: mantener los límites (`SCRIPT_MAX_OPERATIONS`, strings, arrays, maps,
  call levels) sin relajar.
- Sin `unwrap`/`expect` en rutas recuperables de entrada no confiable o
  asignación GPU donde exista fallback; devolver `Option`/`Result`/error/log.
- Un cambio de comportamiento equivalente no exige capa de compatibilidad
  legacy (proyecto personal), pero debe preservar tests y contratos.

## Entorno de arranque y drop order

- Prohibido `std::env::set_var`/`remove_var` en runtime: es UB potencial con
  hilos concurrentes (`getenv`/`setenv`).
- Usar `rai_engine_core::startup_config` (`StartupConfig`, `configure`,
  `configure_scoped`, setters/getters) instalado antes de lanzar hilos del
  motor; el fallback a variables de entorno es solo legacy de lectura.
- Tests: `configure_scoped` + mutex de test, nunca mutar el entorno.
- Única excepción: variables de display Linux en
  `apps/launcher/src/main.rs::configure_linux_display_env` antes de GTK/winit,
  tras `VelopackApp::run`, con comentario `SAFETY`.
- Mantener `VelopackApp::build().run()` como primera sentencia de `main()` y
  aplicar updates solo tras soltar ventana/swapchain/objetos Vulkan.
- Orden de drop: `window` último; el resto de recursos GPU se retiran/drenan
  antes de destruir device/allocator.

## Checklist para PR/agente

- [ ] Sin `unsafe` injustificado; invariantes documentados y precondiciones
      verificadas.
- [ ] FFI valida punteros/aritmética/topes; `catch_unwind` en `extern "C"`;
      salidas liberadas una vez; librería viva hasta quiesce/unload.
- [ ] Recursos GPU solo por retiro/idle; datos por slot con 2 frames;
      transiciones raras con `device_wait_idle`; caches acotadas y limpiadas.
- [ ] `window: Arc<Window>` último campo en structs dueños de GPU.
- [ ] Sin mutación de env en runtime; config vía `startup_config`; tests con
      `configure_scoped` + mutex.
- [ ] Entradas no confiables (`.raiasset`, imágenes, Rhai) con topes; sin
      `unwrap`/`expect` recuperable.
- [ ] `fmt`, `check`, `clippy -D warnings`, `test` y `audit` del crate tocado;
      tests targeted de helpers puros y validation layer debug cuando se pueda
      ejecutar. Sin `#[allow]` para ocultar warnings; Miri para unsafe CPU puro
      cuando sea factible.

## Agentes de IA

Ver `AGENTS.md` y `crates/AGENTS.md`.
