// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, within } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { loadSettings, updateSettings } from '../lib/settings'
import { formatKeys, SHORTCUTS } from '../lib/shortcuts'
import { VIM_HELP } from '../lib/vimHelp'
import { installFakeVault } from '../test/fakeVault'
import ShortcutsPanel from './ShortcutsPanel'

beforeEach(async () => { installFakeVault(); await loadSettings() })
afterEach(() => { cleanup(); clearMocks(); vi.unstubAllGlobals() })

const show = () => {
  const seen = { closed: 0 }
  render(() => <ShortcutsPanel onClose={() => seen.closed++} />)
  return seen
}
const dialog = () => screen.getByRole('dialog', { name: 'Keyboard shortcuts' })
const group = (name: string) => within(screen.getByRole('region', { name }))
const row = (group_: string, label: string) => group(group_).getByText(label).closest('li')!
const rowOf = (label: string) => row(SHORTCUTS.find((s) => s.label === label)!.group, label)

test('it takes the focus and closes three ways', () => {
  const seen = show()
  expect(dialog().getAttribute('aria-modal')).toBe('true')
  // On the list itself, so the arrows and Page Down scroll it at once.
  expect(document.activeElement).toBe(screen.getByRole('region', { name: 'General' }).closest('[tabindex="0"]'))
  expect(fireEvent.mouseDown(dialog())).toBe(true)
  expect(seen.closed).toBe(0)
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(fireEvent.mouseDown(dialog().parentElement!)).toBe(false) // or the keyboard goes to nothing
  fireEvent.click(screen.getByRole('button', { name: 'Close' }))
  expect(seen.closed).toBe(3)
})

test('every row is listed under its group with this system\'s keys', () => {
  show()
  for (const s of SHORTCUTS) {
    expect([...row(s.group, s.label).querySelectorAll('kbd')].map((k) => k.textContent), s.label).toEqual(s.keys.map((k) => formatKeys(k)))
  }
  expect(rowOf('New note').textContent).toContain('Ctrl+N')
})

test('with Vim on, Vim\'s keys say so', async () => {
  show()
  const palette = () => rowOf('Open the palette').textContent
  expect(dialog().textContent).not.toMatch(/outside the editor|not with Vim on|in Vim's Normal/)
  await updateSettings({ editor: { vim: true } })
  expect(rowOf('Close tab').textContent).toContain('outside the editor, or from the palette')
  expect(rowOf('Find').textContent).toContain("not in Vim's Normal mode")
  expect(rowOf('Redo').textContent).toContain("not in Vim's Normal mode")
  // Vim takes this one while inserting too.
  expect(rowOf('Select the next match').textContent).toContain('not with Vim on')
  expect(palette()).toBe('Open the paletteCtrl+P: outside the editorCtrl+KCtrl+P')
  expect(rowOf('Save now').textContent).toBe('Save nowCtrl+S')
  await updateSettings({ editor: { vim: false } })
  expect(dialog().textContent).not.toMatch(/outside the editor|not with Vim on|in Vim's Normal/)
})

test('the Vim part is there with Vim on or off', async () => {
  show()
  for (const vim of [false, true]) {
    await updateSettings({ editor: { vim } })
    for (const { title, rows } of VIM_HELP) {
      const part = screen.getByRole('region', { name: title })
      expect([...part.querySelectorAll('li')].map((li) => li.querySelector('kbd')!.textContent)).toEqual(rows.map(([keys]) => keys))
    }
  }
  expect(VIM_HELP.map((g) => g.title)).toEqual(['Modes', 'Motions', 'Operators and text objects', 'Waymark commands', 'Leaving the editor', 'Known gaps'])
})
