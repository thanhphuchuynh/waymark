// @vitest-environment jsdom
import { EditorState } from '@codemirror/state'
import { EditorView, keymap } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { afterEach, expect, test, vi } from 'vitest'
import { formatKeys, keysOf, matchShortcut, SHORTCUTS } from './shortcuts'
import { tableEditing } from './tables'

afterEach(() => vi.unstubAllGlobals())

const key = (init: KeyboardEventInit) => new KeyboardEvent('keydown', init)
const idOf = (init: KeyboardEventInit) => matchShortcut(key(init))?.id

test('keys are written for the system', () => {
  expect(formatKeys('Mod-Shift-Alt-d')).toBe('Ctrl+Shift+Alt+D')
  expect(formatKeys('Mod-Shift-Alt-d', true)).toBe('⇧⌥⌘D')
  expect(formatKeys('Mod-\\')).toBe('Ctrl+\\')
  expect(formatKeys('Mod-\\', true)).toBe('⌘\\')
  expect(formatKeys('Shift-Tab')).toBe('Shift+Tab')
  expect(formatKeys('Mod-click', true)).toBe('⌘click')
  expect(formatKeys('Esc, then Tab')).toBe('Esc, then Tab')
  expect(keysOf('palette')).toBe('Ctrl+K')
  vi.stubGlobal('navigator', { platform: 'MacIntel' })
  expect(keysOf('palette')).toBe('⌘K')
})

test('modifiers match exactly', () => {
  expect(idOf({ key: 'k', ctrlKey: true })).toBe('palette')
  expect(idOf({ key: 'k', metaKey: true })).toBe('palette')
  expect(idOf({ key: 'K', ctrlKey: true, shiftKey: true })).toBeUndefined()
  expect(idOf({ key: 'k', ctrlKey: true, altKey: true })).toBeUndefined()
  expect(idOf({ key: 'k', ctrlKey: true, metaKey: true })).toBeUndefined()
  expect(idOf({ key: 'k' })).toBeUndefined()
  const due = { key: 'D', code: 'KeyD', ctrlKey: true, shiftKey: true, altKey: true }
  expect(idOf(due)).toBe('due')
  expect(idOf({ ...due, modifierAltGraph: true })).toBeUndefined()
  // Caps Lock turns the letter over, not Shift.
  expect(idOf({ key: 'K', ctrlKey: true, modifierCapsLock: true })).toBe('palette')
})

test('other keyboards work', () => {
  expect(idOf({ key: 'т', code: 'KeyN', ctrlKey: true })).toBe('newNote')
  expect(idOf({ key: 'd', code: 'KeyH', ctrlKey: true, shiftKey: true })).toBe('today')
  expect(idOf({ key: 'h', code: 'KeyD', ctrlKey: true, shiftKey: true })).toBeUndefined()
  expect(idOf({ key: '&', code: 'Digit1', ctrlKey: true })).toBe('focusPane1')
  expect(idOf({ key: '∂', code: 'KeyD', metaKey: true, shiftKey: true, altKey: true })).toBe('due')
  // A sign counts by what it types, also where that takes Shift.
  expect(idOf({ key: '\\', code: 'Minus', ctrlKey: true, shiftKey: true })).toBe('split')
})

test('a key that an input method has used is not ours', () => {
  expect(idOf({ key: 'Process', code: 'KeyK', keyCode: 229, ctrlKey: true })).toBeUndefined()
  // One it left alone is, also in the middle of a word.
  expect(idOf({ key: 'k', code: 'KeyK', keyCode: 75, ctrlKey: true, isComposing: true })).toBe('palette')
})

test('no key is used twice', () => {
  const all = SHORTCUTS.flatMap((s) => s.keys)
  expect(all.filter((k, i) => all.indexOf(k) !== i)).toEqual([])
})

test('the keys in a table are listed', () => {
  const keys = EditorState.create({ extensions: tableEditing(() => true) }).facet(keymap).flat()
    .flatMap(({ key, shift }) => [key!, ...(shift ? [`Shift-${key}`] : [])])
  expect(keys).toEqual(['Tab', 'Shift-Tab', 'Enter', 'Shift-Enter', 'Alt-Enter'])
  expect(SHORTCUTS.flatMap((s) => s.keys)).toEqual(expect.arrayContaining(keys))
})

test('the Vim marks are what Vim takes', () => {
  const takes = (keys: string, insert: boolean) => {
    const parts = keys.split('-')
    const last = parts.pop()!
    const shiftKey = parts.includes('Shift')
    const view = new EditorView({ parent: document.body, extensions: [vim()] })
    try {
      const cm = getCM(view)!
      if (insert) Vim.handleKey(cm, 'i', 'user')
      expect(!!cm.state.vim!.insertMode).toBe(insert)
      const event = key({ key: shiftKey ? last.toUpperCase() : last, ctrlKey: true, shiftKey, altKey: parts.includes('Alt') })
      return !!Vim.findKey(cm, Vim.vimKeyFromEvent(event, cm.state.vim!)!)
    } finally { view.destroy() }
  }
  for (const s of SHORTCUTS) {
    for (const k of s.keys.filter((k) => k.startsWith('Mod-') && k !== 'Mod-click')) {
      expect([k, !!s.vim?.includes(k)]).toEqual([k, takes(k, false) || takes(k, true)])
    }
    // A mark on a key the row doesn't have would never count.
    expect(s.keys).toEqual(expect.arrayContaining(s.vim ?? []))
  }
})
