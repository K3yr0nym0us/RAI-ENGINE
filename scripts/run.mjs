/**
 * Builds and launches RAI-ENGINE for local development.
 *
 * Usage:
 *   yarn dev        -> debug build in target-debug
 *   yarn start      -> release build in target-release
 *   yarn clean:dev  -> cargo clean + debug build in target-debug
 *   yarn clean:start -> cargo clean + release build in target-release
 */
import { spawn, spawnSync } from 'node:child_process'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'Cargo.toml')

const mode = (process.argv[2] ?? 'dev').trim()
const cleanFirst = process.argv.includes('--clean')
if (mode !== 'dev' && mode !== 'start') {
  console.error(`[run] modo desconocido: ${mode || '(vacío)'}. Usa: dev | start`)
  process.exit(2)
}

const profile = mode === 'start' ? 'release' : 'debug'
const targetDir = path.join(root, `target-${profile}`)
process.env.CARGO_TARGET_DIR = targetDir

let releaseOptLevel = 3

function fail(message) {
  console.error(`[run] ${message}`)
  process.exit(1)
}

function invokeCargo(args) {
  const result = spawnSync('cargo', args, {
    cwd: root,
    stdio: 'inherit',
    env: process.env,
  })
  if (result.error) {
    fail(`no se pudo iniciar cargo: ${result.error.message}`)
  }
  return result.status ?? 1
}

function build(extraArgs) {
  const args = ['build', '--manifest-path', manifest]
  if (profile === 'release') args.push('--release')
  args.push(...extraArgs)

  if (profile !== 'release') {
    if (invokeCargo(args) !== 0) fail(`cargo build falló en ${mode}`)
    return
  }

  // rustc can crash (STATUS_ACCESS_VIOLATION) with release opt-level=3 on this
  // workspace. Same fallback as scripts/build-dist.*: clean once and continue
  // with opt-level=2.
  if (releaseOptLevel === 3) {
    if (invokeCargo(args) === 0) return

    console.warn(
      '[run] fallo en release opt-level=3. Limpiando release y reintentando con opt-level=2...',
    )
    if (invokeCargo(['clean', '--manifest-path', manifest, '--release']) !== 0) {
      fail('no se pudo limpiar el perfil release')
    }
    releaseOptLevel = 2
    process.env.CARGO_PROFILE_RELEASE_OPT_LEVEL = '2'
  }

  if (invokeCargo(args) !== 0) fail('cargo build falló con opt-level=2')
}

console.log(`\n==> ${mode} (${profile}) en ${targetDir}`)

if (cleanFirst) {
  const cleanArgs = ['clean', '--manifest-path', manifest]
  if (profile === 'release') cleanArgs.push('--release')
  console.log(`==> limpiando la cache completa de ${targetDir}`)
  if (invokeCargo(cleanArgs) !== 0) fail(`cargo clean falló en ${mode}`)
}

build(['-p', 'rai-editor', '--bin', 'rai_engine_editor'])
build(['-p', 'rai-launcher', '--bin', 'rai_engine_launcher'])

const exe = path.join(
  targetDir,
  profile,
  process.platform === 'win32' ? 'rai_engine_launcher.exe' : 'rai_engine_launcher',
)

console.log(`==> ${exe}\n`)
const child = spawn(exe, [], {
  cwd: root,
  stdio: 'inherit',
  env: process.env,
})
child.on('error', (error) => fail(`no se pudo iniciar el launcher: ${error.message}`))
child.on('close', (code) => process.exit(code ?? 1))
