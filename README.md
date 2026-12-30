<div align="center">
  <img src="assets/RAI-ENGINE-LOGO.png" alt="RAI-ENGINE-LOGO" width="200">
  <p><strong>Motor de videojuegos 2D y 3D con editor nativo e IA integrada</strong></p>
  <p>
    <a href="https://rust-lang.org"><img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust"></a>
    <a href="https://vulkan.org"><img src="https://img.shields.io/badge/Vulkan-A41E22?logo=vulkan&logoColor=white" alt="Vulkan"></a>
    <a href="docs/ai/howto-project.md"><img src="https://img.shields.io/badge/AI%20Assistant-412991" alt="AI Assistant"></a>
    <a href="https://opencode.ai"><img src="https://img.shields.io/badge/OpenCode-000000" alt="OpenCode"></a>
    <a href="https://velopack.io"><img src="https://img.shields.io/badge/Velopack-2E7D32?logo=github&logoColor=white" alt="Velopack"></a>
    <a href="#licencia"><img src="https://img.shields.io/badge/License-MIT%20%2B%20Commons%20Clause-green" alt="License MIT + Commons Clause"></a>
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
* **Asistente de IA Integrado:** **RAI-AGENT** usa el CLI de **OpenCode** instalado en el sistema, con acceso aislado a `docs/ai` y un servidor MCP `rai_engine` (`rai_engine_*`) para consultar estado, controlar el editor/motor y validar eventos. Si OpenCode no está instalado, el editor pide instalarlo para usar el asistente.
* **Proyectos como carpeta:** Cada proyecto es una carpeta autocontenida (escenas en JSON, scripts `.rhai` editables, assets como archivos sueltos), cómoda para git y para mover entre equipos.
* **Auto-actualización Nativa:** **Velopack** descarga las nuevas versiones desde GitHub Releases en segundo plano y las aplica al reiniciar.

---

## IA Integrada (RAI-AGENT)

**RAI-AGENT** es el asistente de IA integrado en el editor: basado en **OpenCode**, corre en local, consulta la documentación del motor y puede automatizar acciones de la UI para ayudarte a programar más rápido, con modelos gratuitos o de pago.

---

## Requisitos Previos

* **Rust y Cargo** (la toolchain se fija en `rust-toolchain.toml`, 1.100.0)
* **Drivers gráficos con soporte Vulkan** y el compilador `glslc` (incluido en el Vulkan SDK en Windows o `glslang-tools` en Linux)
* **Node.js 22.12+ y Yarn 1.22** para `yarn dev` / `yarn start`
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
yarn dev         # debug + arranca el launcher
yarn start       # release optimizado + arranca el launcher
yarn local:dev   # relanza el build debug existente sin recompilar
yarn local:start # relanza el build release existente sin recompilar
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

---

## Pendientes

El trabajo pendiente y las ideas a futuro se gestionan en Trello:

- Tablero **RAI-ENGINE**: https://trello.com/b/1TPXbPAu/rai-engine
- Lista **💡☝️🤓 IDEAS A FUTURO** dentro del tablero.

---

## Documentación Adicional

* [Arquitectura](ARCHITECTURE.md) — Launcher, editor, core y worldgen.
* [Índice General de Documentación](docs/README.md) — Guías detalladas de uso y sistemas internos.
* [IA Integrada (RAI-AGENT)](docs/yaml/plugins/Plugins_Model.yaml) - Runtime OpenCode local, sandbox de docs/ai y modelos gratuitos o de pago.
* [API de Scripting Rhai](docs/yaml/scripting/RHAI_API.yaml) — Referencia de funciones disponibles para programar comportamientos.
* [Guía para Agentes y Contribuidores](AGENTS.md) — Convenciones de arquitectura y reglas del repositorio.
* [Actualizaciones](docs/RELEASE.md) - Auto-actualización con Velopack y GitHub Releases.
* [Empaquetado y Releases](docs/RELEASE.md) - Empaquetado de binarios/assets, instaladores y publicación con Velopack y GitHub Releases.
* [Calidad](docs/RUST_QUALITY.md) - Comprobaciones por crate, gate completo y `scripts/rust-feature-suite.sh`.

---

## Licencia

Código disponible bajo **MIT + Commons Clause** con condiciones adicionales ([LICENSE](LICENSE)):

* Puedes usar, modificar y compartir el motor.
* Puedes vender los juegos y obras creados con él.
* No puedes vender el motor, su editor ni sus herramientas, con o sin cambios.
* Puedes crear y compartir plugins gratuitos; la venta de plugins queda reservada al autor.

Para contribuir, consulta [CONTRIBUTING.md](CONTRIBUTING.md).
