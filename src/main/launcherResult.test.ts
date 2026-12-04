import { describe, expect, it } from 'vitest'

import { isLauncherResult } from './launcherResult'

describe('isLauncherResult', () => {
  it('accepts new 2D and 3D projects', () => {
    expect(isLauncherResult({ type: 'launch', projectType: '2D', save_path: null })).toBe(true)
    expect(isLauncherResult({ type: 'launch', projectType: '3D', save_path: null })).toBe(true)
  })

  it('accepts a saved project with a non-empty path', () => {
    expect(
      isLauncherResult({
        type: 'launch',
        projectType: 'save',
        save_path: 'C:\\projects\\game.save',
      }),
    ).toBe(true)
  })

  it('rejects a saved project without a path', () => {
    expect(isLauncherResult({ type: 'launch', projectType: 'save', save_path: '' })).toBe(false)
    expect(isLauncherResult({ type: 'launch', projectType: 'save', save_path: null })).toBe(false)
  })

  it('rejects a new project carrying a save path', () => {
    expect(
      isLauncherResult({ type: 'launch', projectType: '2D', save_path: 'game.save' }),
    ).toBe(false)
  })

  it('rejects unknown project types', () => {
    expect(isLauncherResult({ type: 'launch', projectType: '4D', save_path: null })).toBe(false)
  })

  it('accepts cancel and error results', () => {
    expect(isLauncherResult({ type: 'cancel' })).toBe(true)
    expect(isLauncherResult({ type: 'error', message: 'No Vulkan' })).toBe(true)
    expect(isLauncherResult({ type: 'error' })).toBe(false)
  })

  it('rejects non-objects', () => {
    expect(isLauncherResult(null)).toBe(false)
    expect(isLauncherResult('cancel')).toBe(false)
  })
})
