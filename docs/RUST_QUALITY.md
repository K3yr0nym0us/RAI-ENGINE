# Calidad Rust (engine)

Gate estricto para el workspace Cargo en `src/main/`.

Crates: `rer-engine-core`, `rer-engine` (editor + motores `engine2d`/`engine3d`).

## Comandos

| Comando | Qué hace |
|---------|----------|
| `yarn rust:fmt` | `cargo fmt --all -- --check` |
| `yarn rust:fmt:fix` | Aplica rustfmt |
| `yarn rust:check` | `cargo check --workspace --all-targets` |
| `yarn rust:clippy` | Clippy con `-D warnings` |
| `yarn rust:test` | `cargo test --workspace --all-features` |
| `yarn rust:audit` | `cargo audit` (requiere `cargo install cargo-audit --locked`) |
| `yarn quality:rust` | fmt + check + clippy + test + audit |
| `yarn quality:frontend` | ESLint + tsc + Vitest coverage |
| `yarn quality` | frontend + rust |

Config: `src/main/rustfmt.toml`, `src/main/clippy.toml`, lints en `Cargo.toml` del workspace.

## Clippy

Warnings = errores. No uses `#[allow(...)]` para ocultar problemas sin justificación técnica real.

## Cargo audit

Integrado en `yarn quality:rust` y en CI. Instala la herramienta una vez:

```bash
cargo install cargo-audit --locked
```

`cargo audit` reporta vulnerabilidades (falla) y avisos unmaintained/unsound (warning; no bloquean por defecto).

## Agentes de IA

Ver `src/main/AGENTS.md` y `AGENTS.md`.
