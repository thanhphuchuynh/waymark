// @vitest-environment jsdom
import { autocompletion, completionStatus, startCompletion } from '@codemirror/autocomplete'
import { undo } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { EditorState, type Extension } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { editorLook, tabKeys } from './editorKeys'
import { DEFAULTS, type EditorSettings } from './settings'
import { tableEditing } from './tables'

beforeAll(() => {
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
const views: EditorView[] = []
afterEach(() => { vi.useRealTimers(); views.splice(0).forEach((v) => v.destroy()); document.body.innerHTML = '' })

/** In the order of EditorPane. ‸ marks the caret, two of them a selection. */
const editor = (marked: string, look: Partial<EditorSettings> = {}, extra: Extension = [], withVim = false) => {
  const [a, b = a] = [...marked].flatMap((c, i) => (c === '‸' ? [i] : []))
  let view: EditorView
  const typing = () => !withVim || !!(view && getCM(view)?.state.vim?.insertMode)
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc: marked.split('‸').join(''),
      selection: { anchor: a, head: a === b ? a : b - 1 },
      extensions: [withVim ? vim() : [], basicSetup, tableEditing(typing), tabKeys(typing), markdown(), editorLook({ ...DEFAULTS.editor, ...look }), extra],
    }),
  })
  views.push(view)
  return view
}
const doc = (v: EditorView) => v.state.doc.toString()
const shown = (v: EditorView) => { const h = v.state.selection.main.head; return doc(v).slice(0, h) + '‸' + doc(v).slice(h) }
/** Whether the key was taken. */
const press = (v: EditorView, key: string, keyCode: number, mods: KeyboardEventInit = {}) => {
  const e = new KeyboardEvent('keydown', { key, keyCode, bubbles: true, cancelable: true, ...mods })
  v.contentDOM.dispatchEvent(e)
  return e.defaultPrevented
}
const tab = (v: EditorView, mods?: KeyboardEventInit) => press(v, 'Tab', 9, mods)
const back = (v: EditorView) => tab(v, { shiftKey: true })
const esc = (v: EditorView) => press(v, 'Escape', 27)
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))

describe('list items', () => {
  test.each<[string, string, Partial<EditorSettings>?]>([
    ['- a\n- b', '- a\n  - b'],
    ['1. a\n2. b', '1. a\n   2. b'],
    ['- [ ] a\n- [ ] b', '- [ ] a\n  - [ ] b'],
    ['10) a\n11) b', '10) a\n    11) b'],
    ['- a\n- b', '- a\n    - b', { tabSize: 4 }],
    ['1. a\n2. b', '1. a\n    2. b', { tabSize: 4 }],
    ['- a\n- b', '- a\n\t- b', { useSpaces: false }],
    ['1. a\n2. b', '1. a\n\t2. b', { useSpaces: false }],
    ['- a\n  - x\n- b', '- a\n  - x\n  - b'],
    ['- a\n\t- x\n\t- b', '- a\n\t- x\n\t\t- b', { useSpaces: false }],
    ['- a\n\n  more\n\n- b', '- a\n\n  more\n\n  - b'],
    ['-   a\n- b', '-   a\n    - b'],
  ])('Tab nests an item under the one above, Shift+Tab brings it back: %j', (flat, nested, look) => {
    const v = editor(flat + '‸', look)
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe(nested + '‸')
    expect(back(v)).toBe(true)
    expect(shown(v)).toBe(flat + '‸')
  })

  test.each([
    '- a‸', // nothing above
    '- a\n  - b‸', // already under it
    '- a\n\ntext\n\n- b‸', // another list
    '- a\n# b\n- c‸',
  ])('an item with nothing to go under stays, and Tab is taken: %j', (marked) => {
    const v = editor(marked, { tabSize: 4 })
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe(marked)
  })

  test('Shift+Tab goes to the indent of the nearest item above that has less', () => {
    const v = editor('- a\n   - b\n      - c‸')
    back(v)
    expect(shown(v)).toBe('- a\n   - b\n   - c‸')
    back(v)
    expect(shown(v)).toBe('- a\n   - b\n- c‸')
    expect(back(v)).toBe(true)
    expect(shown(v)).toBe('- a\n   - b\n- c‸')
  })

  test('several items move together', () => {
    const v = editor('- a\n- ‸b\n\n  - c\n- d‸\n- e')
    tab(v)
    expect(doc(v)).toBe('- a\n  - b\n\n    - c\n  - d\n- e')
    expect(v.state.sliceDoc(v.state.selection.main.from, v.state.selection.main.to)).toBe('b\n\n    - c\n  - d')
    undo(v)
    expect(doc(v)).toBe('- a\n- b\n\n  - c\n- d\n- e')
    tab(v)
    back(v)
    expect(doc(v)).toBe('- a\n- b\n\n  - c\n- d\n- e')
  })

  test('with a plain line among them, every line gets the plain indent', () => {
    const v = editor('1. a\n‸2. b\ntext‸')
    tab(v)
    expect(doc(v)).toBe('1. a\n  2. b\n  text')
    back(v)
    expect(doc(v)).toBe('1. a\n2. b\ntext')
  })

  test('a dash in a code block is text', () => {
    const v = editor('```\n- a\n- b‸\n```')
    tab(v)
    expect(shown(v)).toBe('```\n- a\n- b  ‸\n```')
  })
})

describe('the plain indent', () => {
  test.each<[string, Partial<EditorSettings>]>([['  ', {}], ['    ', { tabSize: 4 }], ['\t', { useSpaces: false }]])('goes in at the caret: %j', (unit, look) => {
    const v = editor('te‸xt', look)
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe(`te${unit}‸xt`)
  })

  test('a selection is indented and never replaced', () => {
    const v = editor('one\nt‸w‸o', { tabSize: 4 })
    tab(v)
    expect(doc(v)).toBe('one\n    two')
    expect(v.state.sliceDoc(v.state.selection.main.from, v.state.selection.main.to)).toBe('w')
  })

  test('Shift+Tab takes one level off, and at the margin nothing', () => {
    const v = editor('   text‸')
    back(v)
    expect(shown(v)).toBe(' text‸')
    back(v)
    expect(shown(v)).toBe('text‸')
    expect(back(v)).toBe(true)
    expect(shown(v)).toBe('text‸')
  })
})

describe('the completion list', () => {
  const link = (options: { label: string }[]) =>
    autocompletion({ override: [(ctx) => { const m = ctx.matchBefore(/\[\[\w*/); return m && { from: m.from + 2, options } }] })
  const open = async (marked: string) => {
    const v = editor(marked, {}, link([{ label: 'Plan' }]))
    startCompletion(v)
    await vi.waitFor(() => expect(completionStatus(v.state)).toBe('active'))
    await wait(100) // CodeMirror ignores the first 75
    return v
  }

  test.each([['see [[P‸', 'see [[Plan‸'], ['- a\n- [[‸', '- a\n- [[Plan‸'], ['| [[‸ | b |\n|---|---|', '| [[Plan‸ | b |\n|---|---|']])('Tab takes an open completion: %j', async (before, after) => {
    const v = await open(before)
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe(after)
  })

  test('Shift+Tab leaves the text alone while it is open', async () => {
    const v = await open('- a\n  - [[‸')
    expect(back(v)).toBe(true)
    expect(shown(v)).toBe('- a\n  - [[‸')
  })

  test('an Esc that closes it is not the Esc before Tab', async () => {
    const v = await open('| [[‸ | b |\n|---|---|')
    esc(v)
    expect(completionStatus(v.state)).toBeNull()
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe('| [[ | b‸ |\n|---|---|')
  })

  // The app asks the vault for titles, so after each letter the old list stays on screen until the answer comes.
  test('a list that waits for new titles is still open: Tab waits for it, and Esc only closes it', async () => {
    const v = await open('| [[‸ | b |\n|---|---|')
    const at = v.state.selection.main.head
    v.dispatch({ changes: { from: at, insert: 'P' }, selection: { anchor: at + 1 }, userEvent: 'input.type' })
    expect(completionStatus(v.state)).toBe('pending')
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe('| [[P‸ | b |\n|---|---|')
    esc(v)
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe('| [[P | b‸ |\n|---|---|')
  })
})

test('Tab in a table goes to the next cell, and is never an indent', () => {
  const v = editor('| a‸ | b |\n|---|---|')
  tab(v)
  expect(shown(v)).toBe('| a | b‸ |\n|---|---|')
  back(v)
  expect(shown(v)).toBe('| a‸ | b |\n|---|---|')
  expect(back(v)).toBe(true)
  expect(shown(v)).toBe('| a‸ | b |\n|---|---|')
})

describe('Esc, then Tab leaves', () => {
  test.each(['text‸', '- a\n- b‸', '| a‸ | b |\n|---|---|'])('from %j', (marked) => {
    const v = editor(marked)
    esc(v)
    expect(tab(v)).toBe(false)
    expect(shown(v)).toBe(marked)
  })

  test("from Vim's insert and normal mode", () => {
    const v = editor('text‸', {}, [], true)
    Vim.handleKey(getCM(v)!, 'i', 'user')
    esc(v)
    expect(getCM(v)!.state.vim!.insertMode).toBe(false)
    expect(tab(v)).toBe(false)
    press(v, 'l', 76)
    expect(tab(v)).toBe(true)
    esc(v)
    expect(tab(v)).toBe(false)
    expect(doc(v)).toBe('text')
  })

  test('for 2 seconds, or until another key', () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    const v = editor('| a‸ | b |\n|---|---|')
    esc(v)
    press(v, 'ArrowLeft', 37)
    expect(tab(v)).toBe(true)
    esc(v)
    vi.advanceTimersByTime(2100)
    expect(tab(v)).toBe(true)
    esc(v)
    vi.advanceTimersByTime(1900)
    expect(tab(v)).toBe(false)
  })
})

test('outside insert mode Tab changes nothing', () => {
  const v = editor('- a\n- bcd‸', {}, [], true)
  expect(tab(v)).toBe(true)
  expect(back(v)).toBe(true)
  Vim.handleKey(getCM(v)!, 'v', 'user')
  Vim.handleKey(getCM(v)!, 'h', 'user')
  expect(tab(v)).toBe(true)
  expect(getCM(v)!.state.vim!.visualMode).toBe(true)
  expect(doc(v)).toBe('- a\n- bcd')
})

test("Tab in Vim's normal mode jumps forward again after Ctrl+O", () => {
  const v = editor('‸one\ntwo\nthree', {}, [], true)
  Vim.handleKey(getCM(v)!, 'G', 'user')
  Vim.handleKey(getCM(v)!, '<C-o>', 'user')
  expect(shown(v)).toBe('‸one\ntwo\nthree')
  tab(v)
  expect(shown(v)).toBe('one\ntwo\n‸three')
})

describe('while an input method composes', () => {
  const compose = (v: EditorView, type: string) => v.contentDOM.dispatchEvent(new CompositionEvent(type, { bubbles: true }))
  const composing = { isComposing: true }

  test.each(['vie‸', '- a\n- vie‸', '| vie‸ | b |\n|---|---|'])('Tab is taken and changes nothing: %j', async (marked) => {
    const v = editor(marked)
    compose(v, 'compositionstart')
    expect(tab(v, composing)).toBe(true) // before the first letter arrives
    const node = v.domAtPos(v.state.selection.main.head).node
    node.nodeValue = node.nodeValue!.replace('vie', 'viê')
    await wait(20)
    expect(v.composing).toBe(true) // from here CodeMirror leaves every key to the input method
    const word = marked.replace('vie', 'viê')
    expect(tab(v, composing)).toBe(true)
    expect(tab(v, { ...composing, shiftKey: true })).toBe(true)
    expect(doc(v)).toBe(word.replace('‸', ''))
    compose(v, 'compositionend')
    // The Tab that ended the word: WebKit reports it after the end, and CodeMirror drops it.
    expect(tab(v)).toBe(true)
    expect(doc(v)).toBe(word.replace('‸', ''))
  })

  test('Tab works again after the word', async () => {
    const v = editor('viê‸')
    compose(v, 'compositionstart')
    compose(v, 'compositionend')
    await wait(120)
    tab(v)
    expect(shown(v)).toBe('viê  ‸')
  })
})
