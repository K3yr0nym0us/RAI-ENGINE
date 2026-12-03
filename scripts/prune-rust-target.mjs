/**
 * Mantiene el target dir de Cargo acotado para el flujo de desarrollo.
 *
 * Uso: node ./scripts/prune-rust-target.mjs <debug|release>
 * - debug   => usa CARGO_TARGET_DIR = src/main/target-debug
 * - release => usa CARGO_TARGET_DIR = src/main/target-release
 *
 * Env:
 *   RER_TARGET_MAX_GB        tope total del target dir      (default 18)
 *   RER_TARGET_CACHE_MAX_GB  tope por caché incremental     (default 2)
 */
import { spawnSync } from 'node:child_process'
import { readdirSync, rmSync, statSync } from 'node:fs'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'src', 'main', 'Cargo.toml')
const profileArg = (process.argv[2] ?? 'debug').trim()
const isRelease = profileArg === 'release'
const targetDirName = isRelease ? 'target-release' : 'target-debug'
const target = path.join(root, 'src', 'main', targetDirName)

const gb = (name, fallback) => {
  const value = Number(process.env[name] ?? fallback)
  return Number.isFinite(value) && value > 0 ? value : fallback
}
const maxBytes = gb('RER_TARGET_MAX_GB', 18) * 1_000_000_000
const cacheMaxBytes = gb('RER_TARGET_CACHE_MAX_GB', 2) * 1_000_000_000

function dirBytes(dir) {
  let total = 0
  let entries
  try {
    entries = readdirSync(dir, { withFileTypes: true })
  } catch {
    return 0
  }
  for (const entry of entries) {
    const full = path.join(dir, entry.name)
    try {
      if (entry.isDirectory()) total += dirBytes(full)
      else if (entry.isFile()) total += statSync(full).size
    } catch {
      // ignorar archivos que desaparezcan
    }
  }
  return total
}

function remove(dir) {
  try {
    rmSync(dir, { recursive: true, force: true })
    return true
  } catch {
    return false
  }
}

const fmt = (bytes) => `${(bytes / 1_000_000_000).toFixed(2)} GB`
let size = dirBytes(target)

if (size <= maxBytes) {
  // Podar incremental desproporcionado dentro del profile actual
  const incrementalDirs = isRelease
    ? [path.join(target, 'release', 'incremental')]
    : [path.join(target, 'debug', 'incremental')]
  for (const cache of incrementalDirs) {
    const cacheSize = dirBytes(cache)
    if (cacheSize > cacheMaxBytes && remove(cache)) {
      console.log(`[prune-target] incremental podado (${fmt(cacheSize)}): ${cache}`)
    }
  }
  console.log(`[prune-target] ${targetDirName} ${fmt(size)} / ${fmt(maxBytes)} — caché conservada`)
  process.exit(0)
}

console.log(
  `[prune-target] ${targetDirName} ${fmt(size)} supera el tope de ${fmt(maxBytes)}: podando cachés...`,
)
for (const rel of isRelease
  ? ['doc', 'release/incremental']
  : ['doc', 'debug/incremental']) {
  const dir = path.join(target, ...rel.split('/'))
  const bytes = dirBytes(dir)
  if (bytes > 0 && remove(dir)) console.log(`[prune-target] - ${rel} (${fmt(bytes)})`)
}

size = dirBytes(target)
if (size <= maxBytes) {
  console.log(`[prune-target] ${targetDirName} reducido a ${fmt(size)}; rebuild incremental disponible`)
  process.exit(0)
}

console.log(`[prune-target] aún ${fmt(size)}: cargo clean completo (perfil ${profileArg})`)
const result = spawnSync(
  'cargo',
  ['clean', '--manifest-path', manifest, '--profile', isRelease ? 'release' : 'dev'],
  { cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_TARGET_DIR: target } },
)
if (result.error || result.status !== 0) {
  console.error('[prune-target] cargo clean falló')
  process.exit(result?.status ?? 1)
}
console.log(`[prune-target] ${targetDirName} ${fmt(dirBytes(target))}; se reconstruirá ${profileArg}`)
