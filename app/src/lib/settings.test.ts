// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { afterEach, beforeEach, expect, test } from 'vitest'
import { installFakeVault } from '../test/fakeVault'
import { DEFAULTS, dismissNotice, loadSettings, settings, settingsNotice, updateSettings } from './settings'

let vault: ReturnType<typeof installFakeVault>
beforeEach(async () => { localStorage.clear(); vault = installFakeVault(); await loadSettings() })
afterEach(() => clearMocks())

const accent = () => document.documentElement.style.getPropertyValue('--accent')

test('the old Vim choice moves once', async () => {
  localStorage.setItem('waymark.vim', '1')
  await loadSettings()
  expect(settings().editor.vim).toBe(true)
  expect(vault.settings.value.editor.vim).toBe(true)
  expect(localStorage.getItem('waymark.vim')).toBeNull()

  localStorage.setItem('waymark.vim', '0')
  vault.sync.calls.length = 0
  await loadSettings()
  expect(localStorage.getItem('waymark.vim')).toBeNull()
  expect(vault.sync.calls.map((c) => c.cmd)).toEqual(['settings_get'])

  localStorage.setItem('waymark.vim', '1')
  vault.settings.refuse = true
  await loadSettings()
  expect(localStorage.getItem('waymark.vim')).toBe('1')
})

test("a change shows at once, and a late answer doesn't undo it", async () => {
  const { layout } = settings()
  const first = updateSettings({ editor: { fontSize: 15 } })
  const second = updateSettings({ editor: { fontSize: 16 } })
  expect(settings().editor).toEqual({ ...DEFAULTS.editor, fontSize: 16 })
  expect(settings().layout).toBe(layout)
  await Promise.all([first, second])
  expect(settings().editor.fontSize).toBe(16)
  expect(vault.settings.value.editor.fontSize).toBe(16)
})

test('the accent is on the page', async () => {
  expect(accent()).toBe('#f2a93b')
  updateSettings({ appearance: { accent: 'teal' } })
  expect(accent()).toBe('#5fc4a6')
  vault.settings.value.appearance.accent = 'coral'
  await loadSettings()
  expect(accent()).toBe('#e07a5f')
})

test('a failure is told and the change stays', async () => {
  expect(settingsNotice()).toBe('')
  vault.settings.refuse = true
  await updateSettings({ editor: { tabSize: 4 } })
  expect(settingsNotice()).toBe("Couldn't save your settings: disk full. They last until you close Waymark.")
  expect(settings().editor.tabSize).toBe(4)
})

test('a later choice of Vim drops the old key that failed to move', async () => {
  localStorage.setItem('waymark.vim', '1')
  vault.settings.refuse = true
  await loadSettings()
  vault.settings.refuse = false
  await updateSettings({ editor: { vim: false } })
  expect(localStorage.getItem('waymark.vim')).toBeNull()
  await loadSettings()
  expect(settings().editor.vim).toBe(false)
})

test('a save that works takes back the failure notice, and no other', async () => {
  vault.settings.refuse = true
  await updateSettings({ editor: { tabSize: 4 } })
  vault.settings.refuse = false
  await updateSettings({ editor: { tabSize: 4 } })
  expect(settingsNotice()).toBe('')

  vault.settings.notice = 'Your file is kept as settings.json.broken.'
  await updateSettings({ editor: { tabSize: 2 } })
  await updateSettings({ editor: { tabSize: 4 } })
  expect(settingsNotice()).toBe('Your file is kept as settings.json.broken.')
})

test('what failed goes with the next change, the latest value of it', async () => {
  vault.settings.refuse = true
  await updateSettings({ editor: { fontSize: 15 } })
  await updateSettings({ editor: { fontSize: 16 } })
  vault.settings.refuse = false
  await updateSettings({ appearance: { accent: 'teal' } })
  expect(vault.settings.value.editor.fontSize).toBe(16)
  expect(vault.settings.value.appearance.accent).toBe('teal')
  expect(settingsNotice()).toBe('')
})

test('the broken-file notice stays until dismissed, beside a failure', async () => {
  const broken = 'Your file is kept as settings.json.broken.'
  localStorage.setItem('waymark.vim', '1')
  vault.settings.notice = broken
  vault.settings.refuse = true
  await loadSettings()
  expect(settingsNotice()).toBe(`${broken} Couldn't save your settings: disk full. They last until you close Waymark.`)
  vault.settings.refuse = false
  await updateSettings({ editor: { tabSize: 4 } })
  expect(settingsNotice()).toBe(broken)
  vault.settings.refuse = true
  await updateSettings({ editor: { tabSize: 2 } })
  dismissNotice()
  expect(settingsNotice()).toBe('')
})
