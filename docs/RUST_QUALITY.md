# Calidad Rust (engine)

Gate estricto para el workspace Cargo en `./`.

Crates: `rai-engine-core`, `rai-engine-vulkan`, `rai-engine-ui`, `rai-plugin-api`, `rai-plugin-host`, `rai-engine-2d`, `rai-engine-3d`, `rai-editor`, `rai-launcher` y `rai-worldgen`.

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

## Agentes de IA

Ver `AGENTS.md` y `crates/AGENTS.md`.
