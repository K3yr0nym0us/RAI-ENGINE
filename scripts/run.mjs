/**
 * Builds and launches RAI-ENGINE for local development.
 *
 * Usage:
 *   yarn dev        -> debug build in target-debug (empties target-ci above 60 GB)
 *   yarn start      -> release build in target-release
 *   yarn clean:dev  -> cargo clean + debug build in target-debug
 *   yarn clean:start -> cargo clean + release build in target-release
 *   yarn local:dev  -> relaunch the existing debug build in target-debug (no rebuild)
 *   yarn local:start -> relaunch the existing release build in target-release (no rebuild)
 */
import { spawn, spawnSync, execFileSync } from 'node:child_process'
import {
  existsSync,
  mkdirSync,
  rmSync,
  statSync,
  copyFileSync,
  renameSync,
  readdirSync,
  createWriteStream,
  readFileSync,
  writeFileSync,
} from 'node:fs'
import os from 'node:os'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
import { stopOrphanedOpenCode } from './stop-orphans.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'Cargo.toml')

const mode = (process.argv[2] ?? 'dev').trim()
const cleanFirst = process.argv.includes('--clean')
const skipBuild = process.argv.includes('--no-build')
// Modo seco: siembra worldgen (abajo) y sale sin lanzar el launcher ni tocar
// la red. Útil para verificar la siembra dev: RAI_ENGINE_SEED_WORLDGEN_ONLY=1
const seedOnly = process.env.RAI_ENGINE_SEED_WORLDGEN_ONLY === '1'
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

/** Verification cache: cargo never prunes it, so `yarn dev` caps its size. */
const CHECK_CACHE_LIMIT_BYTES = 60 * 1024 ** 3

/** True as soon as the files under `dir` add up to more than `limit`. */
function exceedsSize(dir, limit) {
  let total = 0
  const pending = [dir]
  while (pending.length > 0) {
    const current = pending.pop()
    let entries
    try {
      entries = readdirSync(current, { withFileTypes: true })
    } catch {
      continue
    }
    for (const entry of entries) {
      const full = path.join(current, entry.name)
      if (entry.isDirectory()) pending.push(full)
      else if (entry.isFile()) {
        total += statSync(full, { throwIfNoEntry: false })?.size ?? 0
        if (total > limit) return true
      }
    }
  }
  return false
}

function pruneCheckCache() {
  const dir = path.join(root, 'target-ci')
  if (!existsSync(dir) || !exceedsSize(dir, CHECK_CACHE_LIMIT_BYTES)) return
  console.log('==> target-ci supera 60 GB: vaciando')
  // A clean interrupted by a locked file can drop the tag cargo requires.
  const tag = path.join(dir, 'CACHEDIR.TAG')
  if (!existsSync(tag)) writeFileSync(tag, 'Signature: 8a477f597d28d172789f06886806bc55\n')
  // A running check may hold files open: not a reason to stop `yarn dev`.
  if (invokeCargo(['clean', '--manifest-path', manifest, '--target-dir', dir]) !== 0) {
    console.warn('[run] no se pudo vaciar target-ci; se intentará la próxima vez')
  }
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
const mcpExe = path.join(
  path.dirname(editorExe),
  process.platform === 'win32' ? 'rai_engine_mcp.exe' : 'rai_engine_mcp',
)

// World Generator se siembra como instalación local de dev en cada arranque:
// compila `rai-worldgen`, copia la biblioteca a `{userData}/plugins/world-gen/` y deja
// `state.json` con installed+enabled, igual que `install_archive`. Así la
// modal lo muestra instalado/activado sin descarga. Omitir con
// RAI_SKIP_WORLDGEN_INSTALL=1 (alias RER_SKIP_WORLDGEN_INSTALL=1).
const WORLDGEN_ID = 'world-gen'
// Debe coincidir con `version` en plugins/worldgen/Cargo.toml y
// WORLDGEN_VERSION en crates/plugin-host/src/releases.rs.
const WORLDGEN_VERSION = '0.0.2'
const WORLDGEN_LIBRARY_NAME =
  process.platform === 'win32' ? 'rai_worldgen.dll' : 'librai_worldgen.so'

// Espejo de `rai_engine_core::platform::user_data_dir` (rutas absolutas,
// nunca relativas al cwd del launcher/editor).
function userDataDir() {
  if (process.platform === 'win32') {
    const appdata = process.env.APPDATA
    if (!appdata) fail('APPDATA no está definido; no se puede sembrar world-gen')
    for (const name of ['RAI-ENGINE', 'rai-engine']) {
      const dir = path.join(appdata, name)
      if (existsSync(dir)) return dir
    }
    return path.join(appdata, 'RAI-ENGINE')
  }
  const configHome =
    process.env.XDG_CONFIG_HOME?.trim() || path.join(os.homedir(), '.config')
  return path.join(configHome, 'RAI-ENGINE')
}

function copyDirIfChanged(srcDir, destDir) {
  mkdirSync(destDir, { recursive: true })
  for (const name of readdirSync(srcDir)) {
    const src = path.join(srcDir, name)
    const dest = path.join(destDir, name)
    const st = statSync(src)
    if (st.isDirectory()) {
      copyDirIfChanged(src, dest)
    } else {
      if (existsSync(dest) && statSync(dest).size === st.size) continue
      copyReplace(src, dest)
    }
  }
}

function copyReplace(src, dest) {
  try {
    copyFileSync(src, dest)
    return
  } catch {
    // Destino bloqueado (p. ej. DLL cargada): copiar a .tmp y renombrar.
    const tmp = `${dest}.tmp-${process.pid}`
    try {
      copyFileSync(src, tmp)
      rmSync(dest, { force: true })
      renameSync(tmp, dest)
    } catch {
      try {
        rmSync(tmp, { force: true })
      } catch {}
      fail(
        `no se pudo copiar ${dest}. Cierra el editor (yarn dev / yarn start) y vuelve a lanzarlo.`,
      )
    }
  }
}

function seedWorldgenDevInstall() {
  if (
    process.env.RAI_SKIP_WORLDGEN_INSTALL === '1' ||
    process.env.RER_SKIP_WORLDGEN_INSTALL === '1'
  ) {
    console.log('[run] siembra de world-gen omitida (RAI_SKIP_WORLDGEN_INSTALL=1)')
    return
  }

  const librarySrc = path.join(targetDir, profile, WORLDGEN_LIBRARY_NAME)
  if (!existsSync(librarySrc)) {
    // Con build la biblioteca debe existir (cargo ya fallaría antes si no);
    // sin build (`--no-build`) se avisa y se continúa.
    if (!skipBuild) fail(`no se encontró la biblioteca de world-gen: ${librarySrc}`)
    console.warn(
      `[run] world-gen no sembrado: falta ${librarySrc}. Compila primero con \`yarn dev\` o \`yarn start\`.`,
    )
    return
  }

  const destDir = path.join(userDataDir(), 'plugins', WORLDGEN_ID)
  const libraryDest = path.join(destDir, WORLDGEN_LIBRARY_NAME)
  mkdirSync(destDir, { recursive: true })
  copyReplace(librarySrc, libraryDest)

  // Modelos de entorno del worldgen (bundled, no importables por el usuario).
  const modelsSrc = path.join(root, 'plugins', 'worldgen', 'assets', 'models')
  if (existsSync(modelsSrc)) {
    const modelsDest = path.join(destDir, 'models')
    copyDirIfChanged(modelsSrc, modelsDest)
  }

  // state.json compatible con el host: installed/enabled (y el resto de
  // claves existentes, p. ej. preferences, se conservan).
  const statePath = path.join(userDataDir(), 'plugins', 'state.json')
  let state = { installed: {}, enabled: [] }
  try {
    const parsed = JSON.parse(readFileSync(statePath, 'utf8'))
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) state = parsed
  } catch {
    // Primera siembra: estado vacío.
  }
  if (
    !state.installed ||
    typeof state.installed !== 'object' ||
    Array.isArray(state.installed)
  )
    state.installed = {}
  if (!Array.isArray(state.enabled)) state.enabled = []

  const previous = state.installed[WORLDGEN_ID]
  state.installed[WORLDGEN_ID] = {
    version: WORLDGEN_VERSION,
    libraryPath: libraryDest,
    installedAt:
      previous?.installedAt ?? String(Math.floor(Date.now() / 1000)),
    source: 'local-dev',
  }
  if (!state.enabled.includes(WORLDGEN_ID)) state.enabled.push(WORLDGEN_ID)

  mkdirSync(path.dirname(statePath), { recursive: true })
  writeFileSync(statePath, `${JSON.stringify(state, null, 2)}\n`)
  console.log(`==> World Generator (dev) instalado: ${libraryDest}`)
}

// Texture Upscale se siembra igual que world-gen: compila `rai-ai-upscale`,
// copia la biblioteca a `{userData}/plugins/texture-upscale/` y deja
// `state.json` con installed+enabled. Omitir con
// RAI_SKIP_TEXTURE_UPSCALE_INSTALL=1.
const TEXTURE_UPSCALE_ID = 'texture-upscale'
// Debe coincidir con `version` en plugins/ai-upscale/Cargo.toml y
// TEXTURE_UPSCALE_VERSION en crates/plugin-host/src/releases.rs.
const TEXTURE_UPSCALE_VERSION = '0.0.2'
const TEXTURE_UPSCALE_LIBRARY_NAME =
  process.platform === 'win32' ? 'rai_ai_upscale.dll' : 'librai_ai_upscale.so'

function seedTextureUpscaleDevInstall() {
  if (process.env.RAI_SKIP_TEXTURE_UPSCALE_INSTALL === '1') {
    console.log('[run] siembra de texture-upscale omitida (RAI_SKIP_TEXTURE_UPSCALE_INSTALL=1)')
    return
  }

  const librarySrc = path.join(targetDir, profile, TEXTURE_UPSCALE_LIBRARY_NAME)
  if (!existsSync(librarySrc)) {
    if (!skipBuild) fail(`no se encontró la biblioteca de texture-upscale: ${librarySrc}`)
    console.warn(
      `[run] texture-upscale no sembrado: falta ${librarySrc}. Compila primero con \`yarn dev\` o \`yarn start\`.`,
    )
    return
  }

  const destDir = path.join(userDataDir(), 'plugins', TEXTURE_UPSCALE_ID)
  const libraryDest = path.join(destDir, TEXTURE_UPSCALE_LIBRARY_NAME)
  mkdirSync(destDir, { recursive: true })
  copyReplace(librarySrc, libraryDest)

  const statePath = path.join(userDataDir(), 'plugins', 'state.json')
  let state = { installed: {}, enabled: [] }
  try {
    const parsed = JSON.parse(readFileSync(statePath, 'utf8'))
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) state = parsed
  } catch {
    // Primera siembra: estado vacío.
  }
  if (
    !state.installed ||
    typeof state.installed !== 'object' ||
    Array.isArray(state.installed)
  )
    state.installed = {}
  if (!Array.isArray(state.enabled)) state.enabled = []

  const previous = state.installed[TEXTURE_UPSCALE_ID]
  state.installed[TEXTURE_UPSCALE_ID] = {
    version: TEXTURE_UPSCALE_VERSION,
    libraryPath: libraryDest,
    installedAt:
      previous?.installedAt ?? String(Math.floor(Date.now() / 1000)),
    source: 'local-dev',
  }
  if (!state.enabled.includes(TEXTURE_UPSCALE_ID)) state.enabled.push(TEXTURE_UPSCALE_ID)

  mkdirSync(path.dirname(statePath), { recursive: true })
  writeFileSync(statePath, `${JSON.stringify(state, null, 2)}\n`)
  console.log(`==> Texture Upscale (dev) instalado: ${libraryDest}`)
}

// Bundle Real-ESRGAN para dev: el plugin invoca el binario oficial
// `real-esrgan-ncnn-vulkan` por subprocess, así que la siembra debe copiar
// también exe + modelos a `{userData}/plugins/texture-upscale/real-esrgan/`.
// Sin descarga: la primera vez baja el portable upstream pinneado por
// URL + SHA-256 a una caché local; sin red y
// sin caché se avisa y `yarn dev` continúa (los jobs fallarán con el
// mensaje claro del plugin). Upstream no publica checksums: el SHA se
// calculó sobre la descarga oficial de GitHub (xinntao/Real-ESRGAN
// v0.2.5.0, portable 20220424).
const REAL_ESRGAN_PORTABLE =
  process.platform === 'win32'
    ? {
        url: 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip',
        sha256: 'abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d',
        size: 45474481,
        exe: 'realesrgan-ncnn-vulkan.exe',
      }
    : {
        url: 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-ubuntu.zip',
        sha256: 'e5aa6eb131234b87c0c51f82b89390f5e3e642b7b70f2b9bbe95b6a285a40c96',
        size: 46931474,
        exe: 'realesrgan-ncnn-vulkan',
      }
const REAL_ESRGAN_MODELS = [
  'realesr-animevideov3-x2.param',
  'realesr-animevideov3-x2.bin',
]

async function seedRealEsrganBundle() {
  if (process.env.RAI_SKIP_TEXTURE_UPSCALE_INSTALL === '1') {
    console.log('[run] siembra del bundle Real-ESRGAN omitida (RAI_SKIP_TEXTURE_UPSCALE_INSTALL=1)')
    return
  }
  const destDir = path.join(userDataDir(), 'plugins', TEXTURE_UPSCALE_ID, 'real-esrgan')
  const exeDest = path.join(destDir, REAL_ESRGAN_PORTABLE.exe)
  const modelDest = path.join(destDir, 'models', 'realesr-animevideov3-x2.bin')
  if (existsSync(exeDest) && existsSync(modelDest)) {
    console.log('==> Real-ESRGAN (bundle) ya sembrado, sin descarga')
    return
  }
  try {
    const cacheDir = path.join(targetDir, 'real-esrgan-cache')
    const zipPath = path.join(cacheDir, `portable-${process.platform}.zip`)
    mkdirSync(cacheDir, { recursive: true })
    const cacheUsable =
      existsSync(zipPath) &&
      statSync(zipPath).size === REAL_ESRGAN_PORTABLE.size &&
      (await sha256File(zipPath)) === REAL_ESRGAN_PORTABLE.sha256
    if (!cacheUsable) {
      if (existsSync(zipPath)) rmSync(zipPath, { force: true })
      console.log(`==> descargando portable Real-ESRGAN (${REAL_ESRGAN_PORTABLE.url})`)
      const response = await fetch(REAL_ESRGAN_PORTABLE.url)
      if (!response.ok || !response.body) throw new Error(`HTTP ${response.status}`)
      await pipeline(Readable.fromWeb(response.body), createWriteStream(zipPath))
      const sha = await sha256File(zipPath)
      if (sha !== REAL_ESRGAN_PORTABLE.sha256) {
        throw new Error(`SHA-256 del portable no coincide (${sha.slice(0, 12)}…)`)
      }
    }
    const extractDir = path.join(cacheDir, 'extracted')
    rmSync(extractDir, { recursive: true, force: true })
    mkdirSync(extractDir, { recursive: true })
    execFileSync('tar', ['-xf', zipPath, '-C', extractDir])
    mkdirSync(path.join(destDir, 'models'), { recursive: true })
    copyReplace(path.join(extractDir, REAL_ESRGAN_PORTABLE.exe), exeDest)
    const vcomp = path.join(extractDir, 'vcomp140.dll')
    if (existsSync(vcomp)) copyReplace(vcomp, path.join(destDir, 'vcomp140.dll'))
    for (const model of REAL_ESRGAN_MODELS) {
      copyReplace(
        path.join(extractDir, 'models', model),
        path.join(destDir, 'models', model),
      )
    }
    console.log(`==> Real-ESRGAN (bundle dev) sembrado: ${exeDest}`)
  } catch (error) {
    console.warn(
      `[run] bundle Real-ESRGAN no sembrado (${error instanceof Error ? error.message : String(error)}). ` +
        'El plugin Texture Upscale fallará con mensaje claro al mejorar; el editor continúa.',
    )
  }
}

if (skipBuild) {
  // En modo seco no se exige el launcher/editor: basta la biblioteca ya
  // compilada de world-gen para sembrar.
  if (!seedOnly) {
    for (const bin of [exe, editorExe, mcpExe]) {
      if (!existsSync(bin)) {
        fail(
          `no existe el ejecutable ${bin}. Compila primero con \`yarn dev\` o \`yarn start\`.`,
        )
      }
    }
  }
  console.log('==> reutilizando los artefactos existentes (sin compilar)')
} else {
  stopOrphanedOpenCode(root)
  if (mode === 'dev') pruneCheckCache()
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
  build(['-p', 'rai-engine-mcp', '--bin', 'rai_engine_mcp'])
  build(['-p', 'rai-launcher', '--bin', 'rai_engine_launcher'])
  build(['-p', 'rai-worldgen'])
  build(['-p', 'rai-ai-upscale'])
}

seedWorldgenDevInstall()
seedTextureUpscaleDevInstall()
await seedRealEsrganBundle()
if (seedOnly) process.exit(0)


console.log(`==> ${exe}\n`)
const child = spawn(exe, [], {
  cwd: root,
  stdio: 'inherit',
  env: process.env,
})
child.on('error', (error) => fail(`no se pudo iniciar el launcher: ${error.message}`))
child.on('close', (code) => process.exit(code ?? 1))
