import { app, dialog } from 'electron';
import { spawn, type ChildProcess } from 'child_process';
import path from 'path';

import type { ProjectType } from '../shared-types/types';
import {
  isLauncherResult,
  LAUNCHER_RESULT_PREFIX,
  type LauncherResult,
} from './launcherResult';

/** Logs informativos del host Electron: solo con RER_VERBOSE_ELECTRON=1. */
const verboseElectronLogs = process.env.RER_VERBOSE_ELECTRON === '1';
function electronLog(...args: unknown[]): void {
  if (verboseElectronLogs) console.log(...args);
}

// Linux (incl. WSLg): forzar X11/XWayland en los hijos Rust (winit y rfd/GTK).
// Debe fijarse antes de que se inicialicen libwayland/GTK/libGL.
if (process.platform === 'linux') {
  process.env['WAYLAND_DISPLAY'] = ''
  process.env['GDK_BACKEND'] = 'x11'
  process.env['GTK_THEME'] = 'Adwaita-dark'
  process.env['_GTK_THEME_VARIANT'] = 'dark'
}

// ---------------------------------------------------------------------------
// Estado del launcher
// ---------------------------------------------------------------------------
let currentProjectType: ProjectType | null = null
let currentProjectFilePath: string | null = null

/** Launcher Rust: proceso corto que entrega el proyecto elegido por stdout. */
let launcherProcess: ChildProcess | null = null
let launcherStdout = ''
let pendingLaunch: Extract<LauncherResult, { type: 'launch' }> | null = null
let launcherOutcome: 'cancel' | 'error' | null = null

/** El editor Rust se lanza como hijo: Electron sigue vivo para capturar su consola. */
let editorFrameProcess: ChildProcess | null = null
let editorFrameLaunched = false
let editorFrameStopping = false

/** Evita mostrar errores por hijos que matamos nosotros durante el cierre. */
let quitting = false

/** Líneas habituales de Vulkan en Windows que no indican fallo del motor. */
function isBenignEngineStderrLine(line: string): boolean {
  const l = line.toLowerCase()
  return (
    l.includes('loader_get_json')
    || l.includes('eosoverlay')
    || l.includes('galaxyoverlayvklayer')
    || l.includes('unrecognized present mode')
    || l.includes('vk_layer_khronos_validation')
    || l.includes('windows_read_data_files_in_registry')
    || l.includes('does not conform to naming standard')
  )
}

// ---------------------------------------------------------------------------
// Rutas de los binarios Rust
// ---------------------------------------------------------------------------
function engineBinaryName(base: string): string {
  return process.platform === 'win32' ? `${base}.exe` : base
}

function engineBinaryPath(base: string): string {
  const profile = (process.env.RER_ENGINE_PROFILE || 'debug').trim()
  const targetDir = profile === 'release' ? 'target-release' : 'target-debug'
  const profileDir = profile === 'release' ? 'release' : 'debug'
  const binaryName = engineBinaryName(base)
  return app.isPackaged
    ? path.join(process.resourcesPath, 'engine', binaryName)
    : path.join(app.getAppPath(), 'src', 'main', targetDir, profileDir, binaryName)
}

// ---------------------------------------------------------------------------
// Launcher Rust (única UI del arranque)
// ---------------------------------------------------------------------------
function forwardLauncherOutput(line: string): void {
  const trimmed = line.trim()
  if (!trimmed) return
  console.log('[launcher]', trimmed)
}

function resetProjectSelection(): void {
  currentProjectType = null
  currentProjectFilePath = null
}

function returnToLauncher(): void {
  resetProjectSelection()
  editorFrameLaunched = false
  editorFrameStopping = false
  editorFrameProcess = null
  launchLauncher()
}

function applyLaunch(result: Extract<LauncherResult, { type: 'launch' }>): void {
  if (result.projectType === 'save') {
    currentProjectType = null
    currentProjectFilePath = result.save_path
  } else {
    currentProjectType = result.projectType
    currentProjectFilePath = null
  }
}

function handleLauncherLine(line: string): void {
  const trimmed = line.trim()
  if (!trimmed) return

  if (!trimmed.startsWith(LAUNCHER_RESULT_PREFIX)) {
    forwardLauncherOutput(trimmed)
    return
  }

  const raw = trimmed.slice(LAUNCHER_RESULT_PREFIX.length)
  let parsed: unknown
  try {
    parsed = JSON.parse(raw) as unknown
  } catch {
    console.error('[launcher] resultado no es JSON:', raw)
    return
  }

  if (!isLauncherResult(parsed)) {
    console.error('[launcher] resultado con formato inválido:', parsed)
    return
  }

  switch (parsed.type) {
    case 'launch':
      pendingLaunch = parsed
      break
    case 'cancel':
      launcherOutcome = 'cancel'
      app.quit()
      break
    case 'error':
      launcherOutcome = 'error'
      failAndQuit(parsed.message)
      break
  }
}

function consumeLauncherStdout(chunk: string): void {
  launcherStdout += chunk
  let newline = launcherStdout.indexOf('\n')
  while (newline >= 0) {
    const line = launcherStdout.slice(0, newline)
    launcherStdout = launcherStdout.slice(newline + 1)
    handleLauncherLine(line)
    newline = launcherStdout.indexOf('\n')
  }
}

function launchLauncher(): void {
  if (launcherProcess) return
  const launcherPath = engineBinaryPath('rer_engine_launcher')
  launcherStdout = ''
  pendingLaunch = null
  launcherOutcome = null

  const child = spawn(launcherPath, [], {
    stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env },
  })
  launcherProcess = child

  electronLog(`[launcher] ventana Rust: ${launcherPath}`)

  child.stdout?.on('data', (data: Buffer) => {
    consumeLauncherStdout(data.toString('utf8'))
  })
  child.stderr?.on('data', (data: Buffer) => {
    for (const line of data.toString('utf8').split('\n')) {
      if (isBenignEngineStderrLine(line)) continue
      forwardLauncherOutput(line)
    }
  })

  child.on('error', (error) => {
    console.error('[launcher] no se pudo iniciar:', error.message)
    if (launcherProcess === child) launcherProcess = null
    if (!quitting) failAndQuit(`No se pudo iniciar el launcher: ${error.message}`)
  })

  child.on('close', (code) => {
    electronLog(`[launcher] proceso terminado con código ${code}`)
    if (launcherStdout.trim()) handleLauncherLine(launcherStdout)
    launcherStdout = ''
    if (launcherProcess === child) launcherProcess = null
    if (quitting) return

    if (pendingLaunch) {
      const launch = pendingLaunch
      pendingLaunch = null
      applyLaunch(launch)
      startEditorFrame()
      return
    }
    if (launcherOutcome === 'cancel' || launcherOutcome === 'error') {
      launcherOutcome = null
      return
    }
    if (code === 0) {
      // Ventana cerrada sin seleccionar: mismo comportamiento que cancelar.
      app.quit()
      return
    }
    failAndQuit(`El launcher Rust terminó inesperadamente (código ${code}).`)
  })
}

function stopLauncher(): void {
  if (!launcherProcess) return
  const processToStop = launcherProcess
  launcherProcess = null
  if (!processToStop.killed && processToStop.exitCode === null) {
    processToStop.kill()
  }
}

// ---------------------------------------------------------------------------
// Proceso hijo: editor Rust/egui
// ---------------------------------------------------------------------------
/**
 * Muestra solo lo que la consola egui NO muestra.
 *
 * Los eventos del motor (`{"event": ...}`) y los mensajes de control
 * (`{"type": ...}`) ya salen en la consola del editor, traducidos a texto
 * legible. Reenviarlos aquí inunda la terminal de `yarn dev` con
 * `debug_metrics`, hovers y snapshots del `.save`. Solo se conserva el
 * texto suelto (logs fuera del sink, errores de arranque, panics).
 */
function forwardEditorOutput(line: string): void {
  const trimmed = line.trim()
  if (!trimmed) return

  if (trimmed.startsWith('{')) {
    try {
      const msg = JSON.parse(trimmed) as Record<string, unknown>
      if (typeof msg.event === 'string' || typeof msg.type === 'string') return
    } catch {
      // Empieza por '{' pero no es JSON: se trata como texto.
    }
  }
  console.log('[editor]', trimmed)
}

function startEditorFrame(): void {
  if (editorFrameLaunched) return
  editorFrameLaunched = true
  editorFrameStopping = false

  const editorPath = engineBinaryPath('rer_engine_editor')

  // Proyecto nuevo: el launcher elige el motor. Con `.save` solo va la ruta:
  // Rust extrae el ZIP, lee el manifest y decide 2D/3D.
  const args: string[] = []
  if (currentProjectType) {
    args.push('--project-type', currentProjectType)
  }
  if (currentProjectFilePath) args.push('--save-path', currentProjectFilePath)
  args.push('--electron-host')

  editorFrameProcess = spawn(editorPath, args, {
    stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env },
  })

  electronLog(`[editor] ventana egui: ${editorPath}`)
  electronLog(`[editor] args: ${args.join(' ')}`)

  editorFrameProcess.stdout?.on('data', (data: Buffer) => {
    for (const line of data.toString('utf8').split('\n')) forwardEditorOutput(line)
  })
  editorFrameProcess.stderr?.on('data', (data: Buffer) => {
    for (const line of data.toString('utf8').split('\n')) {
      if (isBenignEngineStderrLine(line)) continue
      forwardEditorOutput(line)
    }
  })

  editorFrameProcess.on('close', (code) => {
    electronLog(`[editor] proceso terminado con código ${code}`)
    editorFrameProcess = null
    if (quitting) return

    if (editorFrameStopping) {
      editorFrameStopping = false
      return
    }
    if (code === 0) {
      // Cerrar el editor vuelve al selector de proyecto.
      returnToLauncher()
      return
    }
    failAndQuit(`El editor Rust terminó inesperadamente (código ${code}).`)
  })

  editorFrameProcess.on('error', (err) => {
    console.error('[editor] no se pudo iniciar:', err.message)
    editorFrameProcess = null
    editorFrameLaunched = false
    if (!quitting) failAndQuit(`No se pudo iniciar el editor/motor: ${err.message}`)
  })
}

function stopEditorFrame(): void {
  editorFrameLaunched = false
  if (!editorFrameProcess) return

  editorFrameStopping = true
  const processToStop = editorFrameProcess
  editorFrameProcess = null

  // El editor cierra su motor en el Drop; aquí solo garantizamos que termine.
  setTimeout(() => {
    if (!processToStop.killed && processToStop.exitCode === null) {
      processToStop.kill()
    }
  }, 800)
}

function failAndQuit(message: string): void {
  if (quitting) return
  quitting = true
  stopLauncher()
  stopEditorFrame()
  dialog.showErrorBox('RER-ENGINE', message)
  app.quit()
}

// ---------------------------------------------------------------------------
// Ciclo de vida de la app
// ---------------------------------------------------------------------------
app.whenReady().then(() => {
  // TODO(updater): integración futura de electron-updater / Velopack.
  // Electron se mantiene como proceso principal sin ventanas.
  launchLauncher()
})

app.on('before-quit', () => {
  quitting = true
  stopLauncher()
  stopEditorFrame()
})
