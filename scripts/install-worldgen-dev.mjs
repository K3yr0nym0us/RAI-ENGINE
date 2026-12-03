/**
 * Compila `rer-worldgen` y copia la biblioteca nativa + texturas al directorio
 * de plugins que usa el editor (Windows: `%APPDATA%\RER-ENGINE\plugins\world-gen`;
 * Linux: `$XDG_CONFIG_HOME/RER-ENGINE/plugins/world-gen` o
 * `~/.config/RER-ENGINE/plugins/world-gen`).
 *
 * Lo invocan `yarn rust:build:editor` / `yarn rust:build:editor:release`
 * (predev y yarn start). Uso directo:
 *   node ./scripts/install-worldgen-dev.mjs [debug|release]
 *
 * Omite la copia con `RER_SKIP_WORLDGEN_INSTALL=1`.
 */
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const PLUGIN_ID = 'world-gen'
if (process.platform !== 'win32' && process.platform !== 'linux') {
  fail(`plataforma no soportada: ${process.platform}`)
}
const LIBRARY_NAME =
  process.platform === 'win32' ? 'rer_worldgen.dll' : 'librer_worldgen.so'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const engineDir = path.join(root, 'src', 'main')
const manifest = path.join(engineDir, 'Cargo.toml')

// Paralelismo por defecto; sobrescribible con CARGO_BUILD_JOBS. Bajar a 1-2 si hay crashes intermitentes de rustc.
if (!process.env.CARGO_BUILD_JOBS) {
  process.env.CARGO_BUILD_JOBS = '4'
}

const profile = (process.argv[2] ?? 'debug').trim()

if (profile !== 'debug' && profile !== 'release') {
  console.error(`[worldgen-dev] perfil desconocido: ${profile}. Usa: debug | release`)
  process.exit(1)
}

if (process.env.RER_SKIP_WORLDGEN_INSTALL === '1') {
  console.log('[worldgen-dev] omitido (RER_SKIP_WORLDGEN_INSTALL=1)')
  process.exit(0)
}

function fail(message) {
  console.error(`[worldgen-dev] ${message}`)
  process.exit(1)
}

function userDataDir() {
  if (process.platform === 'linux') {
    const configHome =
      process.env.XDG_CONFIG_HOME?.trim() || path.join(os.homedir(), '.config')
    return path.join(configHome, 'RER-ENGINE')
  }

  const appdata = process.env.APPDATA
  if (!appdata) fail('APPDATA no está definido')
  for (const name of ['RER-ENGINE', 'rer-engine']) {
    const dir = path.join(appdata, name)
    if (fs.existsSync(dir)) return dir
  }
  return path.join(appdata, 'RER-ENGINE')
}

function copyReplace(src, dest) {
  try {
    fs.copyFileSync(src, dest)
    return
  } catch {
    const tmp = `${dest}.tmp`
    try {
      fs.copyFileSync(src, tmp)
      fs.rmSync(dest, { force: true })
      fs.renameSync(tmp, dest)
    } catch {
      try {
        fs.rmSync(tmp, { force: true })
      } catch {
        // ignore cleanup
      }
      fail(
        `no se pudo copiar ${dest}. Cierra el editor (yarn dev / yarn start) y vuelve a lanzarlo.`,
      )
    }
  }
}

function ensurePluginState(libraryPath) {
  const statePath = path.join(userDataDir(), 'plugins', 'state.json')
  let state = { installed: {}, enabled: [] }
  try {
    state = JSON.parse(fs.readFileSync(statePath, 'utf8'))
  } catch {
    // first local install
  }
  if (!state.installed || typeof state.installed !== 'object') state.installed = {}
  if (!Array.isArray(state.enabled)) state.enabled = []

  const previous = state.installed[PLUGIN_ID]
  state.installed[PLUGIN_ID] = {
    version: previous?.version ?? '1.0.0',
    libraryPath,
    installedAt: previous?.installedAt ?? new Date().toISOString(),
    source: 'local-dev',
  }
  if (!state.enabled.includes(PLUGIN_ID)) state.enabled.push(PLUGIN_ID)

  fs.mkdirSync(path.dirname(statePath), { recursive: true })
  fs.writeFileSync(statePath, `${JSON.stringify(state, null, 2)}\n`)
}

const cargoArgs = ['build', '--manifest-path', manifest, '-p', 'rer-worldgen']
if (profile === 'release') cargoArgs.splice(1, 0, '--release')

console.log(`\n==> cargo ${cargoArgs.join(' ')}`)
const built = spawnSync('cargo', cargoArgs, {
  cwd: root,
  stdio: 'inherit',
  env: process.env,
})
if (built.error) fail(`fallo al iniciar cargo: ${built.error.message}`)
if (built.status !== 0) fail(`cargo build rer-worldgen falló con exit ${built.status ?? 1}`)

const targetRoot = process.env.CARGO_TARGET_DIR
  ? path.resolve(root, process.env.CARGO_TARGET_DIR)
  : path.join(engineDir, profile === 'release' ? 'target-release' : 'target-debug')
const librarySrc = path.join(targetRoot, profile, LIBRARY_NAME)
if (!fs.existsSync(librarySrc)) {
  fail(`no se encontró la biblioteca nativa: ${librarySrc}`)
}

const destDir = path.join(userDataDir(), 'plugins', PLUGIN_ID)
const libraryDest = path.join(destDir, LIBRARY_NAME)
fs.mkdirSync(destDir, { recursive: true })
copyReplace(librarySrc, libraryDest)

const terrainSrc = path.join(engineDir, 'worldgen', 'assets', 'terrain')
const terrainDest = path.join(destDir, 'terrain')
if (fs.existsSync(terrainSrc)) {
  fs.mkdirSync(terrainDest, { recursive: true })
  for (const name of fs.readdirSync(terrainSrc)) {
    if (!name.toLowerCase().endsWith('.jpg')) continue
    copyReplace(path.join(terrainSrc, name), path.join(terrainDest, name))
  }
}

ensurePluginState(libraryDest)
console.log(`[worldgen-dev] ${profile} → ${libraryDest}`)
