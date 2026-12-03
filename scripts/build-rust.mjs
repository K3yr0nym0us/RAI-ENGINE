/**
 * Build de los binarios Rust del editor con conjuntos de features aislados.
 *
 * La app Electron lanza SOLO `rer_engine_editor` (ver `startEditorFrame` en
 * src/main/index.ts). Los binarios standalone `rer_engine_2d` / `rer_engine_3d`
 * se usan para depuración y para el instalador, no para `yarn dev` / `yarn start`.
 *
 * `rer-engine-core` NO se compila aquí: es dependencia de `rer-engine` y cargo
 * lo construye ya con el conjunto de features correcto en cada invocación.
 * Compilarlo aparte (sin `vulkan`) era un build redundante que además se
 * recompilaba de nuevo al cambiar de features.
 *
 * En release, si el build falla con `opt-level=3`, se limpian los artefactos
 * release y se reintenta una sola vez con `opt-level=2` (tipo 2). Si ese
 * reintento falla, el script termina con error para evitar artefactos mezclados.
 *
 * Tras el editor, instala el plugin `rer-worldgen` (biblioteca nativa + terrain)
 * en el directorio de datos de la app (Windows: APPDATA; Linux: XDG_CONFIG_HOME
 * o ~/.config), bajo `plugins/world-gen`, para que `yarn dev` / `yarn start`
 * usen la versión local. Ver `scripts/install-worldgen-dev.mjs`.
 *
 * Uso:
 *   node ./scripts/build-rust.mjs <debug|release> <editor|all>
 */
import { spawn, spawnSync } from 'node:child_process'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'src', 'main', 'Cargo.toml')

// Paralelismo por defecto; sobrescribible con CARGO_BUILD_JOBS.
if (!process.env.CARGO_BUILD_JOBS) {
  process.env.CARGO_BUILD_JOBS = '8'
}

const profile = (process.argv[2] ?? 'debug').trim()
const scope = (process.argv[3] ?? 'editor').trim()

if (profile !== 'debug' && profile !== 'release') {
  console.error(`[build-rust] perfil desconocido: ${profile}. Usa: debug | release`)
  process.exit(1)
}
if (scope !== 'editor' && scope !== 'all') {
  console.error(`[build-rust] alcance desconocido: ${scope}. Usa: editor | all`)
  process.exit(1)
}

// Cada binario necesita su propio feature set: cargo unifica features entre
// `-p` de una misma invocación, así que hay que compilarlos por separado.
const targets =
  scope === 'editor'
    ? [['rer_engine_editor', 'editor']]
    : [
        ['rer_engine_2d', 'engine2d'],
        ['rer_engine_3d', 'engine3d'],
        ['rer_engine_editor', 'editor'],
      ]

for (const [binary, feature] of targets) {
  await buildTarget(binary, feature)
}

function cargoArgs(binary, feature) {
  const args = [
    'build',
    '--manifest-path',
    manifest,
    '-p',
    'rer-engine',
    '--bin',
    binary,
    '--no-default-features',
    '--features',
    feature,
  ]
  if (profile === 'release') args.splice(1, 0, '--release')
  return args
}

function runCargo(args, env = process.env) {
  console.log(`\n==> cargo ${args.join(' ')}`)
  return new Promise((resolve) => {
    const child = spawn('cargo', args, {
      cwd: root,
      env,
      stdio: ['inherit', 'pipe', 'pipe'],
    })
    let output = ''
    child.stdout.on('data', (d) => {
      const t = d.toString('utf8')
      output += t
      process.stdout.write(t)
    })
    child.stderr.on('data', (d) => {
      const t = d.toString('utf8')
      output += t
      process.stderr.write(t)
    })
    child.on('error', (error) => {
      console.error(`[build-rust] fallo al iniciar cargo: ${error.message}`)
      process.exit(1)
    })
    child.on('close', (status) => {
      resolve({ status: status ?? 1, output })
    })
  })
}

function parseFailedPackage(output) {
  const match = output.match(/error: could not compile `([^`]+)`/i)
  return match?.[1] ?? null
}

function cleanReleaseArtifacts(env = process.env) {
  const args = ['clean', '--manifest-path', manifest, '--release']
  console.warn('\n[build-rust] Limpiando artefactos release para evitar mezcla de perfiles...')
  const result = spawnSync('cargo', args, { cwd: root, env, stdio: 'inherit' })
  if (result.error || (result.status ?? 1) !== 0) {
    console.error('[build-rust] No se pudo limpiar los artefactos release antes del reintento.')
    process.exit(result?.status ?? 1)
  }
}

async function buildTarget(binary, feature) {
  const args = cargoArgs(binary, feature)

  let { status, output } = await runCargo(args)
  if (status === 0) return

  if (profile !== 'release') {
    console.error(`[build-rust] ${binary} falló con exit ${status}`)
    process.exit(status)
  }

  const failedPkg = parseFailedPackage(output)
  const pkgLabel = failedPkg ? ` (${failedPkg})` : ''
  console.warn(
    `\n[build-rust] ${binary} falló en release opt-level=3${pkgLabel}, exit ${status}. Limpiando release y reintentando una sola vez con opt-level=2...`,
  )

  cleanReleaseArtifacts()

  const opt2Env = {
    ...process.env,
    CARGO_PROFILE_RELEASE_OPT_LEVEL: '2',
  }

  ;({ status, output } = await runCargo(args, opt2Env))
  if (status === 0) return

  const failedPkg2 = parseFailedPackage(output) || failedPkg
  console.error(
    `[build-rust] ${binary} falló tras el reintento opt-level=2${failedPkg2 ? ` (${failedPkg2})` : ''}. Exit ${status}.`,
  )
  process.exit(status)
}

installWorldgenDev(profile)
console.log(`\n[build-rust] ${scope} (${profile}) OK`)

function installWorldgenDev(buildProfile) {
  const script = path.join(root, 'scripts', 'install-worldgen-dev.mjs')
  const result = spawnSync(process.execPath, [script, buildProfile], {
    cwd: root,
    stdio: 'inherit',
    env: process.env,
  })
  if (result.error) {
    console.error(`[build-rust] worldgen-dev: ${result.error.message}`)
    process.exit(1)
  }
  if (result.status !== 0) {
    console.error(`[build-rust] worldgen-dev falló con exit ${result.status ?? 1}`)
    process.exit(result.status ?? 1)
  }
}
