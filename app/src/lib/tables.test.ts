// @vitest-environment jsdom
import { autocompletion, completionStatus, startCompletion } from '@codemirror/autocomplete'
import { redo, undo, undoDepth } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { EditorState, Transaction, type Extension } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { afterEach, beforeAll, describe, expect, test } from 'vitest'
import blocks from '../test/cases/blocks.json'
import cases from '../test/cases/table-commands.json'
import { Mirrored, runTable, tableEdit, tableEditing, type TableAction, type TableEdit } from './tables'

const apply = (text: string, e: TableEdit) =>
  [...e.changes].reverse().reduce((t, c) => t.slice(0, c.from) + c.insert + t.slice(c.to), text)
const split = (s: string) => ({ text: s.replace('‸', ''), at: s.indexOf('‸') })

test.each(cases)('the shared case: $action, $name', (c) => {
  const { text, at } = split(c.before)
  const e = tableEdit(text, at, at, c.action as TableAction)
  if (c.after === null) return expect(e).toBeNull()
  const want = split(c.after!)
  expect(e && apply(text, e)).toBe(want.text)
  expect(e!.cursor).toBe(want.at)
  for (const change of e!.changes) expect(change.from < change.to || change.insert !== '').toBe(true)
})

test('lining up changes only spaces, dashes, colons and missing pipes', () => {
  for (const c of cases.filter((c) => c.action === 'lineUp' && c.after !== null)) {
    const { text, at } = split(c.before)
    for (const change of tableEdit(text, at, at, 'lineUp')!.changes) {
      expect(text.slice(change.from, change.to) + change.insert, c.name).toMatch(/^[ \t\-:|\p{White_Space}]*$/u)
    }
  }
})

// What a merge makes of two devices sending the same insertions: each stands twice, side by side.
test.each(['|---|---|\n', '|:--|--:|\n', '| --- | --- |\n'])('two devices lining up %j still have a table', (delimiter) => {
  const text = `| Item | Who |\n${delimiter}| apples and pears | Ana |`
  const e = tableEdit(text, 0, 0, 'lineUp')!
  const merged = apply(text, { cursor: 0, changes: e.changes.map((c) => ({ ...c, insert: c.insert + c.insert })) })
  expect(tableEdit(merged, 0, 0, 'deleteColumn')).not.toBeNull()
})

test('every table of the shared block cases is found, and no other', () => {
  for (const c of blocks) {
    for (const t of c.tables) {
      const at = c.text.indexOf(t.text)
      expect(tableEdit(c.text, at, at, 'rowBelow'), c.name).not.toBeNull()
    }
    if (!c.tables.length) for (let at = 0; at <= c.text.length; at++) expect(tableEdit(c.text, at, at, 'rowBelow'), c.name).toBeNull()
  }
})

test('a table command in a note of 10,000 lines is not felt', () => {
  const text = 'some text\n'.repeat(10_000) + '\n| a | b |\n|---|---|\n| 1 | 2 |'
  const start = performance.now()
  expect(tableEdit(text, text.length - 3, text.length - 3, 'nextCell')).not.toBeNull()
  expect(performance.now() - start).toBeLessThan(1000) // the target is under 50 ms
})

describe('in the editor', () => {
  beforeAll(() => {
    const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
    Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
    Range.prototype.getBoundingClientRect = rect
  })
  const views: EditorView[] = []
  afterEach(() => { views.splice(0).forEach((v) => v.destroy()); document.body.innerHTML = '' })

  /** In the order of EditorPane: Vim first, the table keys before Markdown's. */
  const state = (marked: string, insertMode: () => boolean, extra: Extension = []) => {
    const { text, at } = split(marked)
    return EditorState.create({ doc: text, selection: { anchor: Math.max(0, at) }, extensions: [extra, basicSetup, tableEditing(insertMode), markdown(), autocompletion()] })
  }
  const editor = (marked: string, insertMode = () => true, extra?: Extension) => {
    const view = new EditorView({ parent: document.body, state: state(marked, insertMode, extra) })
    views.push(view)
    return view
  }
  const doc = (v: EditorView) => v.state.doc.toString()
  const shown = (v: EditorView) => { const h = v.state.selection.main.head; return doc(v).slice(0, h) + '‸' + doc(v).slice(h) }
  const press = (v: EditorView, key: string, mods: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...mods })
    v.contentDOM.dispatchEvent(e)
    return e.defaultPrevented
  }
  const type = (v: EditorView, insert: string) => {
    const from = v.state.selection.main.head
    v.dispatch({ changes: { from, insert }, selection: { anchor: from + insert.length }, userEvent: 'input.type' })
  }
  const move = (v: EditorView, anchor: number) => v.dispatch({ selection: { anchor }, userEvent: 'select' })
  const tick = () => new Promise((r) => setTimeout(r, 5))

  const loose = '|a|b|\n|-|-|\n|1‸|2|\n\ntext'
  const typed = '|a|b|\n|-|-|\n|1xyz|2|\n\ntext'
  const lined = '| a    | b   |\n| ---- | --- |\n| 1xyz | 2   |\n\ntext'

  test('Tab and Shift-Tab move between cells and add a row', () => {
    const v = editor('| a | b |\n|---|---|\n| 1‸ | 2 |')
    expect(press(v, 'Tab')).toBe(true)
    expect(shown(v)).toBe('| a | b |\n|---|---|\n| 1 | 2‸ |')
    press(v, 'Tab')
    expect(shown(v)).toBe('| a | b |\n|---|---|\n| 1 | 2 |\n| ‸ |  |')
    press(v, 'Tab', { shiftKey: true })
    expect(shown(v)).toBe('| a | b |\n|---|---|\n| 1 | 2‸ |\n|  |  |')
  })

  test('Enter adds a row, before Markdown gets it', () => {
    const v = editor('| a |\n|---|\n| 1‸ |')
    press(v, 'Enter')
    expect(shown(v)).toBe('| a |\n|---|\n| 1 |\n| ‸ |')
  })

  test('Shift-Tab in the first cell stays in the editor', () => {
    const v = editor('| a‸ |\n|---|')
    expect(press(v, 'Tab', { shiftKey: true })).toBe(true)
    expect(shown(v)).toBe('| a‸ |\n|---|')
  })

  test('outside a table the keys do what they did', () => {
    const v = editor('a | b‸')
    expect(press(v, 'Tab')).toBe(false)
    expect(press(v, 'Tab', { shiftKey: true })).toBe(false)
    press(v, 'Enter')
    expect(doc(v)).toBe('a | b\n')
  })

  test('nothing happens to a table with insert mode off', () => {
    const v = editor('| a‸ | b |\n|---|---|', () => false)
    expect(press(v, 'Tab')).toBe(false)
    expect(shown(v)).toBe('| a‸ | b |\n|---|---|')
  })

  test('Alt-Enter is a plain line break', () => {
    const v = editor('| a‸ |\n|---|')
    press(v, 'Enter', { altKey: true })
    expect(doc(v)).toBe('| a\n |\n|---|')
  })

  test('the keys give way to an open completion list', async () => {
    const source = () => ({ from: 0, options: [{ label: '| a' }], filter: false })
    const v = editor('| a‸ | b |\n|---|---|', () => true, autocompletion({ override: [source] }))
    startCompletion(v)
    await new Promise((r) => setTimeout(r, 100))
    expect(completionStatus(v.state)).toBe('active')
    press(v, 'Tab')
    expect(shown(v)).toBe('| a‸ | b |\n|---|---|')
  })

  test('leaving an edited table lines it up as one undo step of its own', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    await tick()
    expect(doc(v)).toBe(typed) // not while the caret is in it
    move(v, doc(v).length)
    expect(doc(v)).toBe(typed) // not before the next turn
    await tick()
    expect(doc(v)).toBe(lined)
    expect(v.state.selection.main.head).toBe(lined.length)
    undo(v)
    expect(doc(v)).toBe(typed)
    undo(v)
    expect(doc(v)).toBe(split(loose).text)
  })

  test('undo, then moving in and out, does not line up again', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    move(v, doc(v).length)
    await tick()
    undo(v)
    move(v, 2)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(typed)
    redo(v)
    expect(doc(v)).toBe(lined)
  })

  test('an undo that moves the caret out of the table is not leaving it', async () => {
    const v = editor('|a|b|\n|-|-|\n|1|2|\n\ntex‸t')
    type(v, 'Z') // outside the table
    move(v, 1)
    v.dispatch({ changes: { from: 1, insert: 'q' }, userEvent: 'input.type' })
    undo(v)
    undo(v)
    await tick()
    expect(doc(v)).toBe('|a|b|\n|-|-|\n|1|2|\n\ntext')
  })

  test('a table that was not edited is left alone', async () => {
    const v = editor(loose)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(split(loose).text)
  })

  test('typing elsewhere does not line up the table', async () => {
    const v = editor('|a|b|\n|-|-|\n\ntext‸')
    type(v, ' | more')
    move(v, 0)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe('|a|b|\n|-|-|\n\ntext | more')
  })

  test('changes from elsewhere never line up', async () => {
    const v = editor(loose)
    // The note is replaced from outside while the caret is in a table, and again with the caret moved out.
    v.dispatch({ changes: { from: 13, insert: 'xyz' }, annotations: Mirrored.of(true) })
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).not.toContain('| ')
  })

  test('a change from elsewhere keeps the pending line-up of a table being edited', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    v.dispatch({ changes: { from: doc(v).length, insert: ' more' }, annotations: Mirrored.of(true) })
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(lined + ' more')
  })

  test('deleting a row and typing a new table count as editing', async () => {
    const v = editor('|a|\n|-|\n|long one|\n|b‸|\n\ntext')
    v.dispatch({ changes: { from: 7, to: 18 }, userEvent: 'delete.line' })
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe('| a   |\n| --- |\n| b   |\n\ntext')
  })

  test('the row that Enter leaves behind is gone and the table lined up', async () => {
    const v = editor('|a|\n|-|\n|‸  |')
    press(v, 'ArrowRight')
    v.dispatch({ selection: { anchor: 10 } })
    press(v, 'Enter')
    await tick()
    expect(shown(v)).toBe('| a   |\n| --- |\n\n‸')
  })

  test('nothing is rewritten while an input method composes', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    v.contentDOM.dispatchEvent(new CompositionEvent('compositionstart'))
    expect(runTable(v, 'nextCell')).toBe(false)
    move(v, doc(v).length)
    await new Promise((r) => setTimeout(r, 120))
    expect(doc(v)).toBe(typed)
    v.contentDOM.dispatchEvent(new CompositionEvent('compositionend'))
    await new Promise((r) => setTimeout(r, 200))
    expect(doc(v)).toBe(lined)
  })

  test('a note switched before the next turn is not touched', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    move(v, doc(v).length)
    v.setState(state(loose, () => true))
    await tick()
    expect(doc(v)).toBe(split(loose).text)
  })

  test('two panes: only the pane that typed lines up, and the other takes it', async () => {
    const a = editor(loose), b = editor(loose)
    const send = () => b.dispatch({ changes: { from: 0, to: b.state.doc.length, insert: doc(a) }, annotations: [Mirrored.of(true), Transaction.addToHistory.of(false)] })
    type(a, 'xyz'); send()
    move(b, doc(b).length)
    await tick()
    expect(doc(b)).toBe(typed)
    move(a, doc(a).length)
    await tick()
    expect(doc(a)).toBe(lined)
    send()
    expect(doc(b)).toBe(lined)
    expect(undoDepth(b.state)).toBe(0) // nothing of it is b's own to undo
  })

  test('with Vim: keys only while inserting, motions line up, u takes it back', async () => {
    let view: EditorView
    view = editor(loose, () => !!getCM(view)?.state.vim?.insertMode, vim())
    const cm = getCM(view)!
    press(view, 'Tab')
    expect(doc(view)).toBe(split(loose).text)
    Vim.handleKey(cm, 'i', 'user')
    press(view, 'Tab')
    expect(shown(view)).toBe('|a|b|\n|-|-|\n|1|2‸|\n\ntext')
    press(view, 'Tab', { shiftKey: true })
    type(view, 'xyz')
    Vim.handleKey(cm, '<Esc>', 'user')
    for (const key of ['j', 'j']) Vim.handleKey(cm, key, 'user')
    await tick()
    expect(doc(view)).toBe(lined)
    Vim.handleKey(cm, 'u', 'user')
    expect(doc(view)).toBe(typed)
  })

  test('with Vim: deleting a line in normal mode counts as editing', async () => {
    let view: EditorView
    view = editor('|a|\n|-|\n|long one|\n|b‸|\n\ntext', () => !!getCM(view)?.state.vim?.insertMode, vim())
    const cm = getCM(view)!
    move(view, 9)
    for (const key of ['d', 'd']) Vim.handleKey(cm, key, 'user')
    Vim.handleKey(cm, 'G', 'user')
    await tick()
    expect(doc(view)).toBe('| a   |\n| --- |\n| b   |\n\ntext')
  })
})
