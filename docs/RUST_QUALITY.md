# Calidad Rust (engine)

Gate estricto para el workspace Cargo en `src/main/`.

Crates: `rer-engine-core`, `rer-engine` (editor + motores `engine2d`/`engine3d`), `rer-launcher`, `rer-worldgen`.

Los perfiles están separados a propósito: debug → `src/main/target-debug`, release → `src/main/target-release`, check/test/CI → `src/main/target-ci`. No compiles en `src/main/target`. Define el target antes de los comandos:

```bash
export CARGO_TARGET_DIR=src/main/target-ci       # Linux/macOS
$env:CARGO_TARGET_DIR = "src/main/target-ci"     # Windows PowerShell
```

## Comandos

| Comando | Qué hace |
|---------|----------|
| `cargo fmt --manifest-path src/main/Cargo.toml --all -- --check` | Comprueba rustfmt |
| `cargo fmt --manifest-path src/main/Cargo.toml --all` | Aplica rustfmt |
| `cargo check --manifest-path src/main/Cargo.toml --workspace --all-targets` | Chequeo de tipos |
| `cargo clippy --manifest-path src/main/Cargo.toml --workspace --all-targets --all-features -- -D warnings` | Clippy con `-D warnings` |
| `cargo test --manifest-path src/main/Cargo.toml --workspace --all-features` | Tests del workspace |
| `cargo audit --file src/main/Cargo.lock` | Auditoría (requiere `cargo install cargo-audit --locked`) |
| `bash scripts/rust-feature-suite.sh` | fmt + clippy/test/build con las features reales (2D, 3D, editor, launcher, worldgen) |

Config: `src/main/rustfmt.toml`, `src/main/clippy.toml`, lints en `Cargo.toml` del workspace.

## Clippy

Warnings = errores. No uses `#[allow(...)]` para ocultar problemas sin justificación técnica real.

## Cargo audit

Integrado en CI. Instala la herramienta una vez:

```bash
cargo install cargo-audit --locked
```

`cargo audit` reporta vulnerabilidades (falla) y avisos unmaintained/unsound (warning; no bloquean por defecto).

## Agentes de IA

Ver `src/main/AGENTS.md` y `AGENTS.md`.
