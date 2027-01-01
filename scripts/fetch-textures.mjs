/**
 * Maintainer tool: repacks original images you supply into the committed
 * texture library. Nothing is downloaded and there is no manifest: the engine
 * reads each material's metadata from its folder and file name
 * (`<Name>-<tileMeters>[_role].<ext>`).
 *
 * Usage: node scripts/fetch-textures.mjs <originals dir>
 *
 * `<originals dir>` must contain one subfolder per category (`wood/`,
 * `stone/`, ...) holding the original images named exactly as the final files
 * (`Oak wood-0.8.jpg`, `Oak wood-0.8_normal.jpg`, ...). `tools/texture-pack`
 * compresses them into `assets/texture-library/<category>/`. Keep
 * `LICENSE.txt` updated by hand when adding or replacing assets.
 */
import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync } from 'node:fs'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const originals = path.resolve(
  process.argv[2] ?? path.join(root, 'target-release', 'texture-originals'),
)
const library = path.join(root, 'assets', 'texture-library')

if (!existsSync(originals)) {
  console.error(`[textures] originals folder not found: ${originals}`)
  process.exit(1)
}

const categories = readdirSync(originals, { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && !entry.name.startsWith('.'))
  .map((entry) => entry.name)
  .sort()

if (categories.length === 0) {
  console.error(`[textures] no category folders in ${originals}`)
  process.exit(1)
}

for (const category of categories) {
  const sourceDir = path.join(originals, category)
  const targetDir = path.join(library, category)
  mkdirSync(targetDir, { recursive: true })
  const packed = spawnSync(
    'cargo',
    ['run', '--release', '--locked', '-p', 'rai-texture-pack', '--', sourceDir, targetDir],
    { cwd: root, stdio: 'inherit' },
  )
  if (packed.status !== 0) process.exit(packed.status ?? 1)
}
