/**
 * Build de los binarios Rust del editor con conjuntos de features aislados.
 * Uso: node ./scripts/build-rust.mjs <debug|release> <editor|all>
 */
import { spawn, spawnSync } from 'node:child_process'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifest = path.join(root, 'src', 'main', 'Cargo.toml')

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

const cargoTargetDir = path.join(root, 'src', 'main', profile === 'release' ? 'target-release' : 'target-debug')
process.env.CARGO_TARGET_DIR = cargoTargetDir
console.log(`[build-rust] CARGO_TARGET_DIR=${cargoTargetDir}`)

const targets =
  scope === 'editor'
    ? [
        { packageName: 'rer-engine', binary: 'rer_engine_editor', feature: 'editor' },
        { packageName: 'rer-launcher', binary: 'rer_engine_launcher', feature: null },
      ]
    : [
        { packageName: 'rer-engine', binary: 'rer_engine_2d', feature: 'engine2d' },
        { packageName: 'rer-engine', binary: 'rer_engine_3d', feature: 'engine3d' },
        { packageName: 'rer-engine', binary: 'rer_engine_editor', feature: 'editor' },
        { packageName: 'rer-launcher', binary: 'rer_engine_launcher', feature: null },
      ]

for (const target of targets) {
  await buildTarget(target)
}

function cargoArgs({ packageName, binary, feature }) {
  const args = [
    'build',
    '--manifest-path',
    manifest,
    '-p',
    packageName,
    '--bin',
    binary,
  ]
  if (feature) args.push('--no-default-features', '--features', feature)
  if (profile === 'release') args.splice(1, 0, '--release')
  return args
}

function runCargo(args, env = process.env) {
  console.log(`\n==> cargo ${args.join(' ')}`)
  return new Promise((resolve) => {
    const child = spawn('cargo', args, {
      cwd: root,
      env: {
        ...env,
        CARGO_TERM_COLOR: env.CARGO_TERM_COLOR ?? (process.stdout.isTTY ? 'always' : 'auto'),
      },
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

async function buildTarget(target) {
  const { binary } = target
  const args = cargoArgs(target)

  let { status, output } = await runCargo(args)
  if (status === 0) return

  if (profile !== 'release') {
    console.error(`[build-rust] ${binary} fallo con exit ${status}`)
    process.exit(status)
  }

  const failedPkg = parseFailedPackage(output)
  const pkgLabel = failedPkg ? ` (${failedPkg})` : ''
  console.warn(
    `\n[build-rust] ${binary} fallo en release opt-level=3${pkgLabel}, exit ${status}. Limpiando release y reintentando una vez con opt-level=2...`,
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
    `[build-rust] ${binary} fallo tras reintento opt-level=2${failedPkg2 ? ` (${failedPkg2})` : ''}. Exit ${status}.`,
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
    console.error(`[build-rust] worldgen-dev fallo con exit ${result.status ?? 1}`)
    process.exit(result.status ?? 1)
  }
}