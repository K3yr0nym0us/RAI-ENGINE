<div align="center">
  <img src="assets/RAI-ENGINE-LOGO.png" alt="RAI-ENGINE-LOGO" width="250">
  <p><strong>Motor de videojuegos 2D y 3D con editor nativo e IA integrada</strong></p>
  <p>
    <a href="https://rust-lang.org"><img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust"></a>
    <a href="https://vulkan.org"><img src="https://img.shields.io/badge/Vulkan-A41E22?logo=vulkan&logoColor=white" alt="Vulkan"></a>
    <a href="docs/ai/AI_Assistant_Plugin.yaml"><img src="https://img.shields.io/badge/AI%20Assistant-412991" alt="AI Assistant"></a>
    <a href="https://opencode.ai"><img src="https://img.shields.io/badge/OpenCode-000000" alt="OpenCode"></a>
    <a href="https://velopack.io"><img src="https://img.shields.io/badge/Velopack-2E7D32?logo=github&logoColor=white" alt="Velopack"></a>
    <a href="#licencia"><img src="https://img.shields.io/badge/License-MIT-green" alt="License MIT"></a>
  </p>
  <p>
    <img src="https://img.shields.io/badge/Windows-0078D6?logo=windows&logoColor=white" alt="Windows">
    <img src="https://img.shields.io/badge/Linux-FCC624?logo=linux&logoColor=black" alt="Linux">
  </p>
</div>

---

## Bienvenida

**RAI-ENGINE** es un motor de desarrollo de videojuegos pensado para crear mecánicas de forma directa y rápida, sin perder tiempo en arquitecturas fragmentadas. Todo el escritorio es nativo: un lanzador y un editor construidos en **Rust**, renderizando con **Vulkan** sobre **Ash** y **egui**.

Además, es un motor **potenciado por IA de forma técnica**: el editor integra **RAI-AGENT**, un asistente basado en **OpenCode** que corre en local, trabaja dentro de un workspace aislado con la documentación del motor y puede consultar esa documentación o ejecutar acciones de la UI con modelos gratuitos o de pago. La IA asiste al desarrollo; el render sigue siendo 100 % Vulkan nativo.

---

## Características Principales

* **Dos Motores Especializados:** Entornos independientes optimizados para cada dimensión (`rai_engine_2d` para trabajo en plano y física 2D; `rai_engine_3d` para escenas tridimensionales, carga de modelos `glTF/GLB/FBX`, iluminación y HUD en pantalla).
* **Editor Nativo Integrado:** Interfaz fluida basada en `egui` y `winit` que ejecuta el motor directamente en la misma ventana y contexto gráfico.
* **Gráficos Modernos con Vulkan:** Renderizado acelerado por hardware mediante `Ash` y shaders compilados a SPIR-V.
* **Scripting Integrado:** Lógica de juego rápida y segura con **Rhai** y soporte para flujo visual por nodos.
* **Asistente de IA Integrado:** **RAI-AGENT** instala y ejecuta **OpenCode** como runtime local dentro del editor, en un workspace aislado con `docs/ai`, permisos restringidos y herramientas `rai_ui_*` para consultar la documentación y automatizar acciones del editor.
* **Proyectos Portables:** Empaquetado en archivos `.save` autocontenidos con escenas, recursos, audio y scripts listos para mover entre equipos.
* **Auto-actualización Nativa:** **Velopack** descarga las nuevas versiones desde GitHub Releases en segundo plano y las aplica al reiniciar.

---

## IA Integrada (RAI-AGENT)

La IA de RAI-ENGINE está en el flujo de trabajo del editor, no en el pipeline de render. El plugin `local-ai-assistant` instala **OpenCode** como binario autocontenido (Windows x64; el artefacto Linux está planificado) y lo ejecuta en `127.0.0.1` con autenticación Basic y un perfil XDG aislado. El asistente trabaja dentro de un sandbox con copia de `docs/ai`, permisos restringidos (sin acceso externo: solo lectura de documentación, `glob`/`grep` y herramientas `rai_ui_*`) y un catálogo de modelos gratuitos o de pago seleccionable desde el modal de plugins. Así la IA puede consultar la documentación del motor y ejecutar acciones de UI sin tocar el render Vulkan.

---

## Requisitos Previos

* **Rust y Cargo** (la toolchain se fija en `rust-toolchain.toml`, 1.100.0)
* **Drivers gráficos con soporte Vulkan** y el compilador `glslc` (incluido en el Vulkan SDK en Windows o `glslang-tools` en Linux)
* **Node.js 22+ y Yarn 1.22** para `yarn dev` / `yarn start`
* **.NET 8 SDK** y `vpk` **solo para empaquetar releases**:
  ```bash
  dotnet tool install -g vpk --version 1.2.161
  ```

En sistemas **Debian / Ubuntu**, instala las dependencias del sistema antes de compilar:

```bash
sudo apt-get update && sudo apt-get install -y pkg-config libasound2-dev libudev-dev glslang-tools vulkan-tools mesa-vulkan-drivers
```

---

## Desarrollo

```bash
yarn install   # una sola vez; no hay dependencias externas
yarn dev       # debug + arranca el launcher
yarn start     # release optimizado + arranca el launcher
```

`dev` compila en `target-debug` y `start` en `target-release`.
Si rustc falla en release con `opt-level=3`, el script limpia y reintenta con
`opt-level=2`.

Equivalentes manuales:

```bash
cargo build --manifest-path Cargo.toml -p rai-editor \
  --bin rai_engine_editor

cargo run --manifest-path Cargo.toml -p rai-launcher --bin rai_engine_launcher
```

Para release usa `yarn start`: fija `target-release` y aplica el fallback
`opt-level=2`.

Los perfiles no comparten carpeta de compilación: debug, release y CI viven en
`target-debug`, `target-release` y `target-ci`.
`.cargo/config.toml` fija `target-debug` como valor por defecto (IDE y cargo
manual); release y CI lo sobrescriben con `CARGO_TARGET_DIR`.

El launcher busca `rai_engine_editor` junto a su propio ejecutable. Para usar otra ruta:

```bash
RAI_EDITOR_PATH=/ruta/a/rai_engine_editor  # Windows: set RAI_EDITOR_PATH=...
```

En desarrollo Velopack detecta que la app no está instalada y desactiva las actualizaciones (el footer no muestra estado).

### Calidad

Por cambio, solo el crate tocado (un crate compartido arrastra sus dependientes):

```bash
export CARGO_TARGET_DIR=target-ci   # PowerShell: $env:CARGO_TARGET_DIR = "target-ci"

cargo fmt --manifest-path Cargo.toml --all
cargo check --manifest-path Cargo.toml -p <crate> --all-targets
cargo clippy --manifest-path Cargo.toml -p <crate> --all-targets --all-features -- -D warnings
cargo test --manifest-path Cargo.toml -p <crate>
cargo audit --file Cargo.lock
```

Gate completo, solo para cambios grandes (binarios, features, pipeline de shaders) y antes de empaquetar: `--workspace` en los tres comandos más `bash scripts/rust-feature-suite.sh` (usa `target-ci` por defecto; compila 2D / 3D / editor / launcher / worldgen). La suite tarda mucho: no es el bucle de cada cambio. Detalle en `docs/RUST_QUALITY.md`.

---

## Empaquetado y Releases

Los binarios y assets se preparan en `dist/` y `vpk pack` genera instaladores y paquetes de actualización en `Releases/`:

```powershell
# Windows
./scripts/build-dist.ps1 -Version 0.1.0
```

```bash
# Linux (AppImage)
bash scripts/build-dist.sh 0.1.0
```

El workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) hace lo mismo en `windows-latest` y `ubuntu-latest` al publicar un tag `v*`, y sube los artefactos al release con `vpk upload github`.

### Auto-actualización

`rai_engine_launcher` consulta `https://github.com/K3yr0nym0us/RAI-ENGINE` al arrancar y cada 6 horas. Cuando hay una versión nueva la descarga sola y muestra **«Reiniciar para actualizar»** en el footer. Al pulsarlo se liberan la ventana, el swapchain y los recursos Vulkan antes de que Velopack aplique el paquete y reinicie.

---

## Pendientes

Solo lo que falta; el detalle de sub-pasos, verificación y dependencias está en
[`DEPENDENCY_AUDIT.md`](DEPENDENCY_AUDIT.md).

| Paso | Dificultad | Gana |
|---|---|---|
| Array estándar de texturas según el tier (atlas de splats del terreno) | Media-alta | −75 % de VRAM en el array estándar: 5,25 → 1,33 MiB por capa |
| Arrays por semántica (albedo / normal / ORM) | Alta | Normal maps BC5 directos a la GPU, sin decodificar al cargar |
| Layout de vértice compacto (48 → 24 B estático, 80 → 40 B skinned) | Muy alta | Mitad de VRAM y de ancho de banda de geometría |

Dependencia: los arrays por semántica necesitan primero el array estándar según el
tier, porque ambos tocan el muestreo de splats y los descriptores.

Deudas menores: `wait_for_play_character_model_gpu` sigue esperando en el hilo del
motor (60 s) cuando falta el mesh base del personaje.

---

## Documentación Adicional

* [Arquitectura](ARCHITECTURE.md) — Launcher, editor, core y worldgen.
* [Índice General de Documentación](docs/README.md) — Guías detalladas de uso y sistemas internos.
* [API de Scripting Rhai](docs/yaml/scripting/RHAI_API.yaml) — Referencia de funciones disponibles para programar comportamientos.
* [Guía para Agentes y Contribuidores](AGENTS.md) — Convenciones de arquitectura y reglas del repositorio.

---

## Licencia

Distribuido bajo la licencia **MIT**.
