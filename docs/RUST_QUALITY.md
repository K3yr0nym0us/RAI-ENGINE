# Calidad Rust (engine)

Gate estricto para el workspace Cargo en `./`.

Crates: `rer-engine-core`, `rer-engine-vulkan`, `rer-engine-ui`, `rer-plugin-api`, `rer-plugin-host`, `rer-engine-2d`, `rer-engine-3d`, `rer-editor`, `rer-launcher` y `rer-worldgen`.

Los perfiles están separados a propósito: debug → `target-debug`, release → `target-release`, check/test/CI → `target-ci`. No compiles en `target`. Define el target antes de los comandos:

```bash
export CARGO_TARGET_DIR=target-ci       # Linux/macOS
$env:CARGO_TARGET_DIR = "target-ci"     # Windows PowerShell
```

## Comandos

| Comando | Qué hace |
|---------|----------|
| `cargo fmt --manifest-path Cargo.toml --all -- --check` | Comprueba rustfmt |
| `cargo fmt --manifest-path Cargo.toml --all` | Aplica rustfmt |
| `cargo check --manifest-path Cargo.toml --workspace --all-targets` | Chequeo de tipos |
| `cargo clippy --manifest-path Cargo.toml --workspace --all-targets --all-features -- -D warnings` | Clippy con `-D warnings` |
| `cargo test --manifest-path Cargo.toml --workspace --all-features` | Tests del workspace |
| `cargo audit --file Cargo.lock` | Auditoría (requiere `cargo install cargo-audit --locked`) |
| `bash scripts/rust-feature-suite.sh` | fmt + clippy/test/build de los binarios reales (2D, 3D, editor, launcher, worldgen) |

Config: `./rustfmt.toml`, `./clippy.toml`, lints en `Cargo.toml` del workspace.

## Clippy

Warnings = errores. No uses `#[allow(...)]` para ocultar problemas sin justificación técnica real.

## Cargo audit

Integrado en CI. Instala la herramienta una vez:

```bash
cargo install cargo-audit --locked
```

`cargo audit` reporta vulnerabilidades (falla) y avisos unmaintained/unsound (warning; no bloquean por defecto).

## Agentes de IA

Ver `AGENTS.md` y `crates/AGENTS.md`.
