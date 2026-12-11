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
import {
  existsSync,
  mkdirSync,
  rmSync,
  statSync,
  copyFileSync,
  renameSync,
  readdirSync,
  createWriteStream,
  createReadStream,
  readFileSync,
  writeFileSync,
} from 'node:fs'
import os from 'node:os'
import { createHash } from 'node:crypto'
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
// el ZIP de "latest" se cachea en target-<profile>/opencode-cache/ (gitignored)
// y solo opencode.exe queda junto a rai_engine_editor.exe. Si ya existe, no hay red.
// Sin pin de tamaño: upstream publica versiones nuevas sin avisar en el endpoint
// "latest"; la integridad se valida por ESTRUCTURA del ZIP (zip válido que
// contiene opencode.exe en la raíz), igual que build-dist.ps1.
// Este paso NUNCA hace fallar `yarn dev`: si el exe no está y la descarga falla,
// se avisa con un warning y el editor arranca igual sin asistente IA (al abrir
// el launcher, su chequeo en segundo plano instalará/actualizará OpenCode).
const OPENCODE_URL = 'https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-x64.zip'
const OPENCODE_EXE_NAME = 'opencode.exe'
const OPENCODE_SIDECAR_NAME = 'opencode.sha256'

async function sha256File(filePath) {
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(filePath)) hash.update(chunk)
  return hash.digest('hex')
}

// Devuelve las entradas del ZIP o null si no es un zip legible (corrupto).
function listZipEntries(zipPath) {
  try {
    const listing = execFileSync('tar', ['-tf', zipPath], { encoding: 'utf8' })
    return listing.split(/\r?\n/).filter((line) => line.trim() !== '')
  } catch {
    return null
  }
}

function zipEntriesAreSafe(entries) {
  return entries.every(
    (entry) => !path.isAbsolute(entry) && !entry.split(/[\\/]/).includes('..'),
  )
}

// Sidecar junto al exe (mismo formato que escribe el launcher): permite al
// launcher reutilizar el ZIP cacheado sin re-descargarlo cuando coincide.
function readSidecarFields(sidecarPath) {
  const fields = {}
  try {
    for (const line of readFileSync(sidecarPath, 'utf8').split(/\r?\n/)) {
      const eq = line.indexOf('=')
      if (eq > 0) fields[line.slice(0, eq).trim()] = line.slice(eq + 1).trim()
    }
  } catch {
    // Sin sidecar previo: sin campos.
  }
  return fields
}

async function ensureOpenCodeNextToEditor() {
  const siblingExe = path.join(
    path.dirname(editorExe),
    process.platform === 'win32' ? OPENCODE_EXE_NAME : 'opencode',
  )
  if (existsSync(siblingExe)) {
    console.log('==> OpenCode ya está junto al editor, sin descarga')
    return
  }
  if (process.platform !== 'win32') {
    console.warn(
      '[run] OpenCode no se instala en automático en Linux (sin artefacto todavía); ' +
        'el runtime lo resuelve si colocas el binario junto al editor.',
    )
    return
  }

  const cacheDir = path.join(targetDir, 'opencode-cache')
  const zipPath = path.join(cacheDir, 'opencode-windows-x64.zip')
  let downloadHeaders = {}
  try {
    mkdirSync(cacheDir, { recursive: true })
    // Reutiliza el ZIP cacheado solo si su estructura es válida; si no, re-descarga.
    let entries = existsSync(zipPath) ? listZipEntries(zipPath) : null
    const cacheUsable =
      entries !== null &&
      zipEntriesAreSafe(entries) &&
      entries.some((entry) => entry.replaceAll('\\', '/') === OPENCODE_EXE_NAME)
    if (!cacheUsable) {
      if (existsSync(zipPath)) rmSync(zipPath, { force: true })
      console.log(`==> descargando OpenCode (${OPENCODE_URL})`)
      const response = await fetch(OPENCODE_URL)
      if (!response.ok || !response.body) {
        throw new Error(`HTTP ${response.status}`)
      }
      downloadHeaders = {
        etag: response.headers.get('etag'),
        lastModified: response.headers.get('last-modified'),
      }
      await pipeline(Readable.fromWeb(response.body), createWriteStream(zipPath))
      entries = listZipEntries(zipPath)
      if (entries === null) throw new Error('el ZIP descargado no es un ZIP válido')
      if (!zipEntriesAreSafe(entries)) throw new Error('entrada ZIP insegura en el artefacto')
      if (!entries.some((entry) => entry.replaceAll('\\', '/') === OPENCODE_EXE_NAME)) {
        throw new Error('el ZIP descargado no contiene opencode.exe en la raíz')
      }
    }

    const extractDir = path.join(cacheDir, 'extracted')
    rmSync(extractDir, { recursive: true, force: true })
    mkdirSync(extractDir, { recursive: true })
    execFileSync('tar', ['-xf', zipPath, '-C', extractDir])
    const extractedExe = path.join(extractDir, OPENCODE_EXE_NAME)
    if (!existsSync(extractedExe)) throw new Error('la extracción no produjo opencode.exe')
    copyFileSync(extractedExe, siblingExe)
    console.log(`==> OpenCode instalado junto al editor: ${siblingExe}`)

    // Sidecar best-effort para el chequeo del launcher (nunca debe romper el dev).
    try {
      const zipSha256 = await sha256File(zipPath)
      const exeSha256 = await sha256File(siblingExe)
      const sidecarPath = path.join(path.dirname(siblingExe), OPENCODE_SIDECAR_NAME)
      const previous = readSidecarFields(sidecarPath)
      const keepValidators = previous.zip_sha256 === zipSha256
      const lines = [
        `exe_sha256=${exeSha256}`,
        `zip_sha256=${zipSha256}`,
        `zip_size=${statSync(zipPath).size}`,
      ]
      const etag = downloadHeaders.etag ?? (keepValidators ? previous.etag : null)
      const lastModified =
        downloadHeaders.lastModified ?? (keepValidators ? previous.last_modified : null)
      if (etag) lines.push(`etag=${etag}`)
      if (lastModified) lines.push(`last_modified=${lastModified}`)
      writeFileSync(sidecarPath, `${lines.join('\n')}\n`)
    } catch {
      // El launcher recreará el sidecar en su chequeo al abrir.
    }
  } catch (error) {
    // Un ZIP inválido no debe quedar como caché reutilizable. Y `yarn dev` sigue:
    // sin OpenCode local el asistente IA no estará disponible en esta sesión.
    try {
      rmSync(zipPath, { force: true })
    } catch {}
    console.warn(
      `[run] OpenCode no disponible (${error instanceof Error ? error.message : String(error)}). ` +
        'Sin OpenCode local el asistente IA no estará disponible; el editor continúa.',
    )
  }
}

// World Generator se siembra como instalación local de dev en cada arranque
// (restauración del histórico `install-worldgen-dev.mjs`, borrado al crear
// este run.mjs): compila `rai-worldgen`, copia la biblioteca (+ texturas de
// terreno si cambiaron) a `{userData}/plugins/world-gen/` y deja
// `state.json` con installed+enabled, igual que `install_archive`. Así la
// modal lo muestra instalado/activado sin descarga. Omitir con
// RAI_SKIP_WORLDGEN_INSTALL=1 (alias legado RER_SKIP_WORLDGEN_INSTALL=1).
const WORLDGEN_ID = 'world-gen'
// Debe coincidir con `version` en plugins/worldgen/Cargo.toml y
// WORLDGEN_VERSION en crates/plugin-host/src/releases.rs.
const WORLDGEN_VERSION = '2.0.0'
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
    // sin build (`--no-build`) se avisa y se continúa, como OpenCode.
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

  // Texturas de terreno junto a la DLL (las usa el engine en paquetes sin
  // checkout). Copia solo si falta o cambió el tamaño: son ~99 MB en total.
  const terrainSrc = path.join(root, 'plugins', 'worldgen', 'assets', 'terrain')
  if (existsSync(terrainSrc)) {
    const terrainDest = path.join(destDir, 'terrain')
    for (const name of readdirSync(terrainSrc)) {
      if (!name.toLowerCase().endsWith('.jpg')) continue
      const src = path.join(terrainSrc, name)
      const dest = path.join(terrainDest, name)
      if (existsSync(dest) && statSync(dest).size === statSync(src).size) continue
      mkdirSync(terrainDest, { recursive: true })
      copyReplace(src, dest)
    }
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

if (skipBuild) {
  // En modo seco no se exige el launcher/editor: basta la biblioteca ya
  // compilada de world-gen para sembrar.
  if (!seedOnly) {
    for (const bin of [exe, editorExe]) {
      if (!existsSync(bin)) {
        fail(
          `no existe el ejecutable ${bin}. Compila primero con \`yarn dev\` o \`yarn start\`.`,
        )
      }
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
  build(['-p', 'rai-worldgen'])
}

seedWorldgenDevInstall()
if (seedOnly) process.exit(0)

await ensureOpenCodeNextToEditor()

console.log(`==> ${exe}\n`)
const child = spawn(exe, [], {
  cwd: root,
  stdio: 'inherit',
  env: process.env,
})
child.on('error', (error) => fail(`no se pudo iniciar el launcher: ${error.message}`))
child.on('close', (code) => process.exit(code ?? 1))
