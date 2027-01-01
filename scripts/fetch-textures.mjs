/**
 * Maintainer tool: regenerates the texture library committed to
 * assets/texture-library from the CC0 sources in assets/texture-library.json.
 * Builds and installs never download anything: they use the committed files.
 *
 * Usage: node scripts/fetch-textures.mjs [originals cache directory]
 *
 * ambientCG materials (default): only the listed entries of each ZIP archive
 * are downloaded (HTTP ranges into the ZIP), so nothing is ever extracted from
 * a path chosen by the archive. Poly Haven materials (`"download": "direct"`):
 * every file is downloaded from its own URL with HTTP ranges and resume.
 * Files are verified against pinned SHA-256 hashes, partial downloads resume,
 * and existing files are skipped. tools/texture-pack then compresses them.
 *
 * Manifest, per material: every `{ entry, size, sha256, url? }` object is a
 * file, read from its own `url` or else the material's. `color` -> <id>.jpg,
 * `thumb` -> <id>.png and any other key -> <id>_<key>.jpg (normal, roughness,
 * metalness; taken from the 2K archive, the largest side the renderer uses
 * for maps). An optional `colorGain` [r, g, b] darkens the packed colour map
 * and thumbnail.
 */
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
import { inflateRawSync } from 'node:zlib'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const manifestPath = path.join(root, 'assets', 'texture-library.json')

const HEADERS = { 'User-Agent': 'asset-fetcher/1.0' }
const MAX_FILE_BYTES = 64 * 1024 * 1024
const MAX_DIRECTORY_BYTES = 1024 * 1024
const CHUNK_BYTES = 4 * 1024 * 1024
const TIMEOUT_MS = 60_000

async function fetchRange(url, range) {
  const response = await fetch(url, {
    headers: { ...HEADERS, Range: `bytes=${range}` },
    signal: AbortSignal.timeout(TIMEOUT_MS),
  })
  // Anything but 206 would hand us the whole archive.
  if (response.status !== 206) {
    await response.body?.cancel()
    throw new Error(`HTTP ${response.status} for a range request`)
  }
  return Buffer.from(await response.arrayBuffer())
}

/** Central directory of a remote ZIP (no ZIP64: archives are far below 4 GB). */
async function readDirectory(url) {
  const tail = await fetchRange(url, '-65557')
  const end = tail.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]))
  if (end < 0) throw new Error('not a ZIP archive')
  const size = tail.readUInt32LE(end + 12)
  const offset = tail.readUInt32LE(end + 16)
  if (size === 0 || size > MAX_DIRECTORY_BYTES) throw new Error('unexpected ZIP directory')
  const directory = await fetchRange(url, `${offset}-${offset + size - 1}`)

  const entries = new Map()
  for (let at = 0; at + 46 <= directory.length; ) {
    if (directory.readUInt32LE(at) !== 0x02014b50) throw new Error('corrupt ZIP directory')
    const nameLength = directory.readUInt16LE(at + 28)
    entries.set(directory.toString('utf8', at + 46, at + 46 + nameLength), {
      method: directory.readUInt16LE(at + 10),
      compressed: directory.readUInt32LE(at + 20),
      header: directory.readUInt32LE(at + 42),
    })
    at += 46 + nameLength + directory.readUInt16LE(at + 30) + directory.readUInt16LE(at + 32)
  }
  return entries
}

async function fetchEntry(url, entries, file, dest) {
  const entry = entries.get(file.entry)
  if (!entry) throw new Error(`${file.entry} is not in the archive`)
  if (entry.compressed > MAX_FILE_BYTES) throw new Error(`${file.entry} is too large`)

  const header = await fetchRange(url, `${entry.header}-${entry.header + 29}`)
  const start = entry.header + 30 + header.readUInt16LE(26) + header.readUInt16LE(28)

  const part = `${dest}.part`
  let done = existsSync(part) ? statSync(part).size : 0
  if (done > entry.compressed) {
    rmSync(part)
    done = 0
  }
  while (done < entry.compressed) {
    const length = Math.min(CHUNK_BYTES, entry.compressed - done)
    const chunk = await fetchRange(url, `${start + done}-${start + done + length - 1}`)
    if (chunk.length !== length) throw new Error('short range response')
    appendFileSync(part, chunk)
    done += length
  }

  let data = readFileSync(part)
  if (entry.method === 8) data = inflateRawSync(data, { maxOutputLength: file.size })
  const sha = createHash('sha256').update(data).digest('hex')
  if (data.length !== file.size || sha !== file.sha256) {
    rmSync(part, { force: true })
    throw new Error(`${file.entry} does not match the pinned SHA-256`)
  }
  writeFileSync(part, data)
  renameSync(part, dest)
}

async function fetchDirect(url, file, dest) {
  const part = `${dest}.part`
  let done = existsSync(part) ? statSync(part).size : 0
  if (done > file.size) {
    rmSync(part)
    done = 0
  }
  while (done < file.size) {
    const end = Math.min(file.size - 1, done + CHUNK_BYTES - 1)
    const response = await fetch(url, {
      headers: { ...HEADERS, Range: `bytes=${done}-${end}` },
      signal: AbortSignal.timeout(TIMEOUT_MS),
    })
    if (response.status === 200) {
      // Range ignored: the body is the whole file.
      const data = Buffer.from(await response.arrayBuffer())
      if (data.length !== file.size) {
        rmSync(part, { force: true })
        throw new Error(`${file.entry} has an unexpected size`)
      }
      writeFileSync(part, data)
      break
    }
    if (response.status !== 206) {
      await response.body?.cancel()
      throw new Error(`HTTP ${response.status} for a range request`)
    }
    const chunk = Buffer.from(await response.arrayBuffer())
    if (chunk.length !== end - done + 1) {
      rmSync(part, { force: true })
      throw new Error('short range response')
    }
    appendFileSync(part, chunk)
    done += chunk.length
  }

  const data = readFileSync(part)
  const sha = createHash('sha256').update(data).digest('hex')
  if (data.length !== file.size || sha !== file.sha256) {
    rmSync(part, { force: true })
    throw new Error(`${file.entry} does not match the pinned SHA-256`)
  }
  renameSync(part, dest)
}

/** Returns the number of materials still missing. Never throws on network errors. */
async function fetchOriginals(destDir) {
  const { materials } = JSON.parse(readFileSync(manifestPath, 'utf8'))
  const pending = []
  for (const material of materials) {
    if (!/^[a-z0-9_]+$/.test(material.id)) throw new Error(`invalid material id: ${material.id}`)
    const files = Object.entries(material)
      .filter(([, file]) => typeof file?.entry === 'string')
      .map(([key, file]) => {
        const suffix = key === 'color' ? '' : `_\$\{key\}`
        const ext = path.extname(file.entry).toLowerCase()
        const name = material.id + suffix + ext
        return { ...file, url: file.url ?? material.url, dest: path.join(destDir, name), key }
      })
      .filter((file) => statSync(file.dest, { throwIfNoEntry: false })?.size !== file.size)
    if (files.length > 0) pending.push({ material, files })
  }
  // A material with no thumb entry uses its colour map as the thumbnail source.
  for (const { material, files } of pending) {
    const hasThumb = files.some((f) => f.key === 'thumb') || existsSync(path.join(destDir, `${material.id}.png`)) || existsSync(path.join(destDir, `${material.id}.jpg`))
    if (!hasThumb) {
      const color = path.join(destDir, `${material.id}${path.extname(material.color?.entry ?? '.jpg').toLowerCase()}`)
      const thumb = path.join(destDir, `${material.id}.png`)
      if (existsSync(color) && !existsSync(thumb)) {
        // texture-pack opens by content; keep a copy with .png name for classification.
        writeFileSync(thumb, readFileSync(color))
      }
    }
  }
  if (pending.length === 0) {
    console.log('==> texture library already present, no download')
    return 0
  }

  const bytes = pending.flatMap((p) => p.files).reduce((sum, file) => sum + file.size, 0)
  console.log(
    `==> downloading ${pending.length} CC0 textures from ambientCG and Poly Haven (about ${Math.round(bytes / 2 ** 20)} MiB)`,
  )
  mkdirSync(destDir, { recursive: true })
  let missing = pending.length
  let failuresInARow = 0
  for (const { material, files } of pending) {
    try {
      const directories = new Map()
      for (const file of files) {
        if (material.download === 'direct') {
          if (!file.url.startsWith('https://')) throw new Error(`${file.entry} has no URL`)
          await fetchDirect(file.url, file, file.dest)
        } else {
          if (!directories.has(file.url)) directories.set(file.url, await readDirectory(file.url))
          await fetchEntry(file.url, directories.get(file.url), file, file.dest)
        }
      }
      missing -= 1
      failuresInARow = 0
      console.log(`    ${material.id} (${material.asset})`)
    } catch (error) {
      console.warn(`[textures] ${material.id}: ${error.cause?.code ?? error.message}`)
      // Offline: do not wait for a timeout on every material.
      failuresInARow += 1
      if (failuresInARow === 2) break
    }
  }
  if (missing > 0) {
    console.warn(`[textures] ${missing} textures missing; they will be retried on the next run`)
  }
  return missing
}

function writeLicense(libraryDir) {
  const { materials, source, license } = JSON.parse(readFileSync(manifestPath, 'utf8'))
  const line = (m) => {
    const page = m.page ?? (m.download === 'direct' ? m.url : `${source}/view?id=${m.asset}`)
    return `${m.id}: ${page}${m.colorGain ? ' (colour darkened)' : ''}`
  }
  const bySource = (name) => materials.filter((m) => (m.source ?? 'ambientCG') === name).map(line)
  const sources = [...new Set(materials.map((m) => m.source ?? 'ambientCG'))]
  const labels = {
    ambientCG: `ambientCG (${source})`,
    'Poly Haven': 'Poly Haven (https://polyhaven.com)',
    TextureCan: 'TextureCan (https://www.texturecan.com)',
  }
  const blocks = sources.flatMap((name) => ['', `${labels[name] ?? name}:`, ...bySource(name)])
  writeFileSync(
    path.join(libraryDir, 'LICENSE.txt'),
    [
      `Textures from ${sources.map((n) => labels[n] ?? n).join(', ')},`,
      `released under ${license} (https://creativecommons.org/publicdomain/zero/1.0/).`,
      'Recompressed for RAI-ENGINE.',
      ...blocks,
      '',
    ].join('\n'),
  )
}

const originals = path.resolve(
  process.argv[2] ?? path.join(root, 'target-release', 'texture-originals'),
)
const library = path.join(root, 'assets', 'texture-library')
const gains = JSON.parse(readFileSync(manifestPath, 'utf8'))
  .materials.filter((m) => m.colorGain)
  .map((m) => `${m.id}=${m.colorGain.join(',')}`)
// A partial library is never packed.
if ((await fetchOriginals(originals)) !== 0) process.exit(1)
rmSync(library, { recursive: true, force: true })
const packed = spawnSync(
  'cargo',
  ['run', '--release', '--locked', '-p', 'rai-texture-pack', '--', originals, library, ...gains],
  { cwd: root, stdio: 'inherit' },
)
if (packed.status !== 0) process.exit(packed.status ?? 1)
writeLicense(library)

