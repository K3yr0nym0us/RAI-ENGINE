<div align="center">
  <img src="src/resources/RER-ENGINE-LOGO.png" alt="RER-ENGINE-LOGO" width="250">
  <p><strong>Motor de videojuegos 2D y 3D con editor nativo integrado</strong></p>
  <p>
    <a href="https://rust-lang.org"><img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust"></a>
    <a href="https://vulkan.org"><img src="https://img.shields.io/badge/Vulkan-A41E22?logo=vulkan&logoColor=white" alt="Vulkan"></a>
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

**RER-ENGINE** es un motor de desarrollo de videojuegos pensado para crear mecánicas de forma directa y rápida, sin perder tiempo en arquitecturas fragmentadas. Todo el escritorio es nativo: un lanzador y un editor construidos en **Rust**, renderizando con **Vulkan** sobre **Ash** y **egui**.

---

## Características Principales

* **Dos Motores Especializados:** Entornos independientes optimizados para cada dimensión (`rer_engine_2d` para trabajo en plano y física 2D; `rer_engine_3d` para escenas tridimensionales, carga de modelos `glTF/GLB`, iluminación y HUD en pantalla).
* **Editor Nativo Integrado:** Interfaz fluida basada en `egui` y `winit` que ejecuta el motor directamente en la misma ventana y contexto gráfico.
* **Gráficos Modernos con Vulkan:** Renderizado acelerado por hardware mediante `Ash` y shaders compilados a SPIR-V.
* **Scripting Integrado:** Lógica de juego rápida y segura con **Rhai** y soporte para flujo visual por nodos.
* **Proyectos Portables:** Empaquetado en archivos `.save` autocontenidos con escenas, recursos, audio y scripts listos para mover entre equipos.
* **Auto-actualización Nativa:** **Velopack** descarga las nuevas versiones desde GitHub Releases en segundo plano y las aplica al reiniciar.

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

`dev` compila en `src/main/target-debug` y `start` en `src/main/target-release`.
Si rustc falla en release con `opt-level=3`, el script limpia y reintenta con
`opt-level=2`.

Equivalentes manuales:

```bash
cargo build --manifest-path src/main/Cargo.toml -p rer-engine \
  --bin rer_engine_editor --no-default-features --features editor

cargo run --manifest-path src/main/Cargo.toml -p rer-launcher --bin rer_engine_launcher
```

Para release usa `yarn start`: fija `target-release` y aplica el fallback
`opt-level=2`.

Los perfiles no comparten carpeta de compilación: debug, release y CI viven en
`src/main/target-debug`, `src/main/target-release` y `src/main/target-ci`.
`.cargo/config.toml` fija `target-debug` como valor por defecto (IDE y cargo
manual); release y CI lo sobrescriben con `CARGO_TARGET_DIR`.

El launcher busca `rer_engine_editor` junto a su propio ejecutable. Para usar otra ruta:

```bash
RER_EDITOR_PATH=/ruta/a/rer_engine_editor  # Windows: set RER_EDITOR_PATH=...
```

En desarrollo Velopack detecta que la app no está instalada y desactiva las actualizaciones (el footer no muestra estado).

### Calidad

```bash
export CARGO_TARGET_DIR=src/main/target-ci   # PowerShell: $env:CARGO_TARGET_DIR = "src/main/target-ci"

cargo fmt --manifest-path src/main/Cargo.toml --all
cargo check --manifest-path src/main/Cargo.toml --workspace --all-targets
cargo clippy --manifest-path src/main/Cargo.toml --workspace --all-targets --all-features -- -D warnings
cargo test --manifest-path src/main/Cargo.toml --workspace --all-features
bash scripts/rust-feature-suite.sh   # usa target-ci por defecto; 2D / 3D / editor / worldgen
cargo audit --file src/main/Cargo.lock
```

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

`rer_engine_launcher` consulta `https://github.com/K3yr0nym0us/RER-ENGINE` al arrancar y cada 6 horas. Cuando hay una versión nueva la descarga sola y muestra **«Reiniciar para actualizar»** en el footer. Al pulsarlo se liberan la ventana, el swapchain y los recursos Vulkan antes de que Velopack aplique el paquete y reinicie.

---

## Documentación Adicional

* [Arquitectura](ARCHITECTURE.md) — Launcher, editor, core y worldgen.
* [Índice General de Documentación](docs/README.md) — Guías detalladas de uso y sistemas internos.
* [API de Scripting Rhai](docs/yaml/scripting/RHAI_API.yaml) — Referencia de funciones disponibles para programar comportamientos.
* [Guía para Agentes y Contribuidores](AGENTS.md) — Convenciones de arquitectura y reglas del repositorio.

---

## Licencia

Distribuido bajo la licencia **MIT**.
