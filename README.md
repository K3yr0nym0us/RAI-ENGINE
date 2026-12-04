<div align="center">
  <img src="src/resources/RER-ENGINE-LOGO.png" alt="RER-ENGINE-LOGO">
  <h1>RER-ENGINE</h1>
  <p><strong>Motor de videojuegos 2D y 3D con editor nativo integrado</strong></p>
  <p>
    <a href="https://rust-lang.org"><img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust"></a>
    <a href="https://vulkan.org"><img src="https://img.shields.io/badge/Vulkan-A41E22?logo=vulkan&logoColor=white" alt="Vulkan"></a>
    <a href="https://electronjs.org"><img src="https://img.shields.io/badge/Electron-47848F?logo=electron&logoColor=white" alt="Electron"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-green" alt="License MIT"></a>
  </p>
  <p>
    <img src="https://img.shields.io/badge/Windows-0078D6?logo=windows&logoColor=white" alt="Windows">
    <img src="https://img.shields.io/badge/Linux-FCC624?logo=linux&logoColor=black" alt="Linux">
  </p>
</div>

---

## Bienvenida

**RER-ENGINE** es un motor de desarrollo de videojuegos pensado para crear mecánicas de forma directa y rápida, sin perder tiempo en arquitecturas fragmentadas. Combina un lanzador ligero en escritorio con un editor nativo de alto rendimiento construido desde cero sobre **Rust** y **Vulkan**.

---

## Características Principales

* **Dos Motores Especializados:** Entornos independientes optimizados para cada dimensión (`rer_engine_2d` para trabajo en plano y física 2D; `rer_engine_3d` para escenas tridimensionales, carga de modelos `glTF/GLB`, iluminación y HUD en pantalla).
* **Editor Nativo Integrado:** Interfaz fluida basada en `egui` y `winit` que ejecuta el motor directamente en la misma ventana y contexto gráfico.
* **Gráficos Modernos con Vulkan:** Renderizado acelerado por hardware mediante `Ash` y shaders compilados a SPIR-V.
* **Scripting Integrado:** Lógica de juego rápida y segura con **Rhai** y soporte para flujo visual por nodos.
* **Proyectos Portables:** Empaquetado en archivos `.save` autocontenidos con escenas, recursos, audio y scripts listos para mover entre equipos.

---

## Arquitectura en Resumen

* **Selector de Proyectos (Electron + React + TypeScript):** Interfaz de bienvenida para crear o abrir proyectos `.save`, elegir idioma y lanzar el entorno adecuado.
* **Editor y Núcleo (Rust + Ash/Vulkan + egui):** Gestiona el viewport, la escena, las propiedades de entidades, la física con Rapier y la ejecución en tiempo real.

---

## Requisitos Previos

* **Node.js 22** y **Yarn**
* **Rust y Cargo** (gestionados automáticamente mediante `rust-toolchain.toml`)
* **Drivers gráficos con soporte Vulkan** y el compilador `glslc` (incluido en el Vulkan SDK en Windows o `glslang-tools` en Linux)

En sistemas **Debian / Ubuntu**, instala las dependencias del sistema antes de compilar:

```bash
sudo apt-get update && sudo apt-get install -y pkg-config libasound2-dev libudev-dev glslang-tools vulkan-tools mesa-vulkan-drivers
```

---

## Instalación y Uso

Clona el repositorio e instala las dependencias iniciales:

```bash
git clone https://github.com/K3yr0nym0us/RER-ENGINE.git
cd RER-ENGINE
yarn
```

### Comandos Principales

* **Iniciar en modo desarrollo (compilación rápida):**
  ```bash
  yarn dev
  ```
* **Iniciar con el motor optimizado (mayor rendimiento gráfico):**
  ```bash
  yarn start
  ```
* **Iniciar solo la interfaz del lanzador (sin recompilar Rust):**
  ```bash
  yarn dev:local
  ```
* **Generar el paquete distribuible (instalador para Windows o Linux):**
  ```bash
  yarn dist
  ```

---

## Documentación Adicional

* [Índice General de Documentación](docs/README.md) — Guías detalladas de uso y sistemas internos.
* [API de Scripting Rhai](docs/yaml/scripting/RHAI_API.yaml) — Referencia de funciones disponibles para programar comportamientos.
* [Guía para Agentes y Contribuidores](AGENTS.md) — Convenciones de arquitectura y reglas del repositorio.

---

## Licencia

Distribuido bajo la licencia **MIT**. Consulta `package.json` para más información.
