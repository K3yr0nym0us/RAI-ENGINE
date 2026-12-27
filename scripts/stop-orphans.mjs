/**
 * Stops OpenCode servers orphaned by a dead editor, which keep their exe
 * locked and make `cargo clean` fail. Only processes whose executable lives in
 * this repo's target-* folders and whose parent is gone are touched.
 */
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, readlinkSync } from 'node:fs'
import path from 'node:path'
import process from 'node:process'

const windows = process.platform === 'win32'
const exeName = windows ? 'opencode.exe' : 'opencode'

function insideTargetDir(root, exe) {
  const relative = path.relative(root, exe)
  if (path.isAbsolute(relative)) return false
  const [first, ...rest] = relative.split(path.sep)
  return rest.length > 0 && first.toLowerCase().startsWith('target-')
}

function windowsProcesses() {
  const script =
    '[Console]::OutputEncoding = [Text.Encoding]::UTF8; ' +
    'Get-CimInstance Win32_Process | ForEach-Object { [pscustomobject]@{ ' +
    'pid = $_.ProcessId; ppid = $_.ParentProcessId; exe = $_.ExecutablePath; ' +
    'started = if ($_.CreationDate) { $_.CreationDate.Ticks } else { 0 } } } | ' +
    'ConvertTo-Json -Compress'
  const output = execFileSync(
    'powershell.exe',
    ['-NoProfile', '-NonInteractive', '-Command', script],
    { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 },
  )
  const list = [JSON.parse(output)].flat()
  const byPid = new Map(list.map((entry) => [entry.pid, entry]))
  return list.map((entry) => {
    const parent = byPid.get(entry.ppid)
    // A "parent" younger than its child is a reused pid: the real one is gone.
    const orphan = !parent || parent.started > entry.started
    return { pid: entry.pid, exe: entry.exe, orphan }
  })
}

/** Linux reparents orphans to init or to the user's systemd (subreaper). */
function linuxProcesses() {
  const found = []
  for (const name of readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue
    try {
      const exe = readlinkSync(`/proc/${name}/exe`).replace(/ \(deleted\)$/, '')
      const status = readFileSync(`/proc/${name}/status`, 'utf8')
      const ppid = Number(/^PPid:\s*(\d+)/m.exec(status)?.[1])
      const orphan = ppid <= 1 || readFileSync(`/proc/${ppid}/comm`, 'utf8').trim() === 'systemd'
      found.push({ pid: Number(name), exe, orphan })
    } catch {
      // Exited meanwhile, or another user's process.
    }
  }
  return found
}

export function stopOrphanedOpenCode(root) {
  try {
    // Repeated because stopping one orphan can orphan its own OpenCode child.
    for (let pass = 0; pass < 4; pass += 1) {
      const orphans = (windows ? windowsProcesses() : linuxProcesses()).filter(
        ({ exe, orphan }) =>
          orphan &&
          exe &&
          path.basename(exe).toLowerCase() === exeName &&
          insideTargetDir(root, exe),
      )
      if (orphans.length === 0) return
      for (const { pid, exe } of orphans) {
        console.log(`==> cerrando OpenCode huérfano (pid ${pid}): ${exe}`)
        process.kill(pid, 'SIGKILL')
      }
      // Windows releases the image lock shortly after the process ends.
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 500)
    }
  } catch (error) {
    console.warn(`[run] no se pudieron cerrar OpenCode huérfanos (${error.message})`)
  }
}
