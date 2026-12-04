import type { ProjectType } from '../shared-types/types'

/**
 * Result emitted by `rer_engine_launcher` on stdout:
 * `RER_LAUNCHER_RESULT <json>`.
 *
 * The UI locale is not part of this contract: the launcher and the editor
 * persist it themselves in the shared settings file.
 */
export type LauncherResult =
  | { type: 'launch'; projectType: ProjectType; save_path: null }
  | { type: 'launch'; projectType: 'save'; save_path: string }
  | { type: 'cancel' }
  | { type: 'error'; message: string }

export const LAUNCHER_RESULT_PREFIX = 'RER_LAUNCHER_RESULT '

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

export function isLauncherResult(value: unknown): value is LauncherResult {
  if (!isRecord(value)) return false

  if (value.type === 'cancel') return true
  if (value.type === 'error') return typeof value.message === 'string'
  if (value.type !== 'launch') return false

  if (value.projectType === 'save') {
    return typeof value.save_path === 'string' && value.save_path.trim().length > 0
  }
  if (value.projectType === '2D' || value.projectType === '3D') {
    return value.save_path === null || value.save_path === undefined
  }
  return false
}
