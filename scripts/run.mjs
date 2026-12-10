/**
 * Builds and launches RAI-ENGINE for local development.
 *
 * Usage:
 *   yarn dev        -> debug build in target-debug
 *   yarn start      -> release build in target-release
 *   yarn clean:dev  -> cargo clean + debug build in target-debug
 *   yarn clean:start -> cargo clean + release build in target-release
 *   yarn local:dev  -> relaunch the existing debug build in target-debug (no rebuild)
 *   yarn local:start -> relaunch the existing release build in target-release (no rebuild)
 */
import { spawn, spawnSync, execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, rmSync, statSync, copyFileSync, createWriteStream } from 'node:fs'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'Cargo.toml')

const mode = (process.argv[2] ?? 'dev').trim()
const cleanFirst = process.argv.includes('--clean')
const skipBuild = process.argv.includes('--no-build')
if (mode !== 'dev' && mode !== 'start') {
  console.error(`[run] modo desconocido: ${mode || '(vacío)'}. Usa: dev | start`)
  process.exit(2)
}
if (cleanFirst && skipBuild) {
  // --clean borra los artefactos que --no-build espera reutilizar: son contradictorios.
  console.error('[run] --clean y --no-build no se pueden combinar. Usa uno u otro.')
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

const exe = path.join(
  targetDir,
  profile,
  process.platform === 'win32' ? 'rai_engine_launcher.exe' : 'rai_engine_launcher',
)
const editorExe = path.join(
  targetDir,
  profile,
  process.platform === 'win32' ? 'rai_engine_editor.exe' : 'rai_engine_editor',
)

// OpenCode se instala JUNTO al editor en tiempo de build (nunca en runtime):
// el ZIP pineado se cachea en target-<profile>/opencode-cache/ (gitignored),
// se verifica el tamaño exacto igual que build-dist.ps1 y solo opencode.exe
// queda junto a rai_engine_editor.exe. Si ya existe, no hay red.
const OPENCODE_URL = 'https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-x64.zip'
const OPENCODE_EXPECTED_SIZE = 135308214

async function ensureOpenCodeNextToEditor() {
  const siblingExe = path.join(
    path.dirname(editorExe),
    process.platform === 'win32' ? 'opencode.exe' : 'opencode',
  )
  if (existsSync(siblingExe)) {
    console.log('==> OpenCode ya está junto al editor, sin descarga')
    return
  }
  if (process.platform !== 'win32') {
    console.warn(
      '[run] OpenCode no se instala en automático en Linux (sin artefacto pineado todavía); ' +
        'el runtime lo resuelve si colocas el binario junto al editor.',
    )
    return
  }

  const cacheDir = path.join(targetDir, 'opencode-cache')
  const zipPath = path.join(cacheDir, 'opencode-windows-x64.zip')
  mkdirSync(cacheDir, { recursive: true })
  if (!existsSync(zipPath) || statSync(zipPath).size !== OPENCODE_EXPECTED_SIZE) {
    console.log(`==> descargando OpenCode (${OPENCODE_URL})`)
    const response = await fetch(OPENCODE_URL)
    if (!response.ok || !response.body) {
      fail(`descarga de OpenCode falló (HTTP ${response.status})`)
    }
    await pipeline(Readable.fromWeb(response.body), createWriteStream(zipPath))
    const size = statSync(zipPath).size
    if (size !== OPENCODE_EXPECTED_SIZE) {
      fail(
        `ZIP de OpenCode con tamaño inesperado: ${size} bytes (esperado ${OPENCODE_EXPECTED_SIZE}). ` +
          'Si upstream publicó una versión nueva, actualiza el pin en run.mjs y build-dist.ps1.',
      )
    }
  }

  const extractDir = path.join(cacheDir, 'extracted')
  rmSync(extractDir, { recursive: true, force: true })
  mkdirSync(extractDir, { recursive: true })
  // Entry safety: reject absolute or parent-traversing entries before extract.
  const listing = execFileSync('tar', ['-tf', zipPath], { encoding: 'utf8' })
  const entries = listing.split(/\r?\n/).filter((line) => line.trim() !== '')
  for (const entry of entries) {
    if (path.isAbsolute(entry) || entry.split(/[\\/]/).includes('..')) {
      fail(`entrada ZIP insegura en el artefacto de OpenCode: ${entry}`)
    }
  }
  if (!entries.some((entry) => entry.replaceAll('\\', '/') === 'opencode.exe')) {
    fail('el ZIP de OpenCode no contiene opencode.exe en la raíz')
  }
  execFileSync('tar', ['-xf', zipPath, '-C', extractDir])
  const extractedExe = path.join(extractDir, 'opencode.exe')
  if (!existsSync(extractedExe)) {
    fail('la extracción no produjo opencode.exe')
  }
  copyFileSync(extractedExe, siblingExe)
  console.log(`==> OpenCode instalado junto al editor: ${siblingExe}`)
}

if (skipBuild) {
  for (const bin of [exe, editorExe]) {
    if (!existsSync(bin)) {
      fail(
        `no existe el ejecutable ${bin}. Compila primero con \`yarn dev\` o \`yarn start\`.`,
      )
    }
  }
  console.log('==> reutilizando los artefactos existentes (sin compilar)')
} else {
  if (cleanFirst) {
    const cleanArgs = ['clean', '--manifest-path', manifest]
    if (profile === 'release') cleanArgs.push('--release')
    console.log(`==> limpiando la cache completa de ${targetDir}`)
    if (invokeCargo(cleanArgs) !== 0) fail(`cargo clean falló en ${mode}`)
  }

  // Puffin profiling is dev-only: release builds never enable the feature.
  const editorArgs = ['-p', 'rai-editor', '--bin', 'rai_engine_editor']
  if (profile !== 'release') editorArgs.push('--features', 'profiling')
  build(editorArgs)
  build(['-p', 'rai-launcher', '--bin', 'rai_engine_launcher'])
}

await ensureOpenCodeNextToEditor()

console.log(`==> ${exe}\n`)
const child = spawn(exe, [], {
  cwd: root,
  stdio: 'inherit',
  env: process.env,
})
child.on('error', (error) => fail(`no se pudo iniciar el launcher: ${error.message}`))
child.on('close', (code) => process.exit(code ?? 1))
