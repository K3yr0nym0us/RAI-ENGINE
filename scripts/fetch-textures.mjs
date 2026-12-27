/**
 * Fetches the built-in CC0 texture library listed in assets/texture-library.json.
 *
 * Usage: node scripts/fetch-textures.mjs <destination directory>
 *
 * Only the listed entries of each ambientCG archive are downloaded (HTTP ranges
 * into the ZIP), so nothing is ever extracted from a path chosen by the archive.
 * Files are verified against pinned SHA-256 hashes, partial downloads resume,
 * and existing files are skipped.
 *
 * Manifest, per material: every `{ entry, size, sha256, url? }` object is a
 * file, read from its own `url` or else the material's. `color` -> <id>.jpg,
 * `thumb` -> <id>.png and any other key -> <id>_<key>.jpg (normal, roughness,
 * metalness; taken from the 2K archive, the largest side the renderer uses
 * for maps).
 */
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
import { fileURLToPath, pathToFileURL } from 'node:url'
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

/** Returns the number of materials still missing. Never throws on network errors. */
export async function seedTextureLibrary(destDir) {
  const { materials } = JSON.parse(readFileSync(manifestPath, 'utf8'))
  const pending = []
  for (const material of materials) {
    if (!/^[a-z0-9_]+$/.test(material.id)) throw new Error(`invalid material id: ${material.id}`)
    const files = Object.entries(material)
      .filter(([, file]) => typeof file?.entry === 'string')
      .map(([key, file]) => {
        const suffix = key === 'color' || key === 'thumb' ? '' : `_${key}`
        const name = material.id + suffix + path.extname(file.entry).toLowerCase()
        return { ...file, url: file.url ?? material.url, dest: path.join(destDir, name) }
      })
      .filter((file) => statSync(file.dest, { throwIfNoEntry: false })?.size !== file.size)
    if (files.length > 0) pending.push({ material, files })
  }
  if (pending.length === 0) {
    console.log('==> texture library already present, no download')
    return 0
  }

  const bytes = pending.flatMap((p) => p.files).reduce((sum, file) => sum + file.size, 0)
  console.log(
    `==> downloading ${pending.length} CC0 textures from ambientCG (about ${Math.round(bytes / 2 ** 20)} MiB)`,
  )
  mkdirSync(destDir, { recursive: true })
  let missing = pending.length
  let failuresInARow = 0
  for (const { material, files } of pending) {
    try {
      const directories = new Map()
      for (const file of files) {
        if (!directories.has(file.url)) directories.set(file.url, await readDirectory(file.url))
        await fetchEntry(file.url, directories.get(file.url), file, file.dest)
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const destination = process.argv[2]
  if (!destination) {
    console.error('usage: node scripts/fetch-textures.mjs <destination directory>')
    process.exit(2)
  }
  // Packaging must not ship a partial library.
  process.exit((await seedTextureLibrary(path.resolve(destination))) === 0 ? 0 : 1)
}
