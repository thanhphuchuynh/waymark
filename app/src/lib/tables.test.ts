// @vitest-environment jsdom
import { autocompletion, completionStatus, startCompletion } from '@codemirror/autocomplete'
import { indentMore, redo, undo, undoDepth } from '@codemirror/commands'
import { markdown } from '@codemirror/lang-markdown'
import { EditorState, Text, Transaction, type Extension } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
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
  // Where the edit starts and ends decides what a merge makes of it: every app sends the same.
  if ('sends' in c) expect(e!.changes).toEqual(c.sends)
})

test('lining up changes only spaces, dashes, colons and missing pipes', () => {
  for (const c of cases.filter((c) => c.action === 'lineUp' && c.after !== null)) {
    const { text, at } = split(c.before)
    for (const change of tableEdit(text, at, at, 'lineUp')!.changes) {
      // A combining mark goes with the pipe or the space before it: they are one character.
      expect(text.slice(change.from, change.to) + change.insert, c.name).toMatch(/^([ \t\-:|\p{White_Space}][\p{M}\u200d]?)*$/u)
    }
  }
})

// What a merge makes of two devices sending the same insertions: each stands twice, side by side.
const wide = 'apples and pears'
test.each([
  '|---|---|', '|----|----|', '|---|---|---|', '|:--|--:|', '|:---|---:|', '|---:|---:|', '| --- | --- |', '|:-:|:-:|',
])('two devices lining up %s still have a table, whichever column is wide', (delimiter) => {
  const columns = delimiter.split('|').length - 2
  for (let w = 0; w < columns; w++) {
    const row = (cell: (i: number) => string) => `|${Array.from({ length: columns }, (_, i) => cell(i)).join('|')}|`
    const text = [row(() => 'a'), delimiter, row((i) => (i === w ? wide : 'b'))].join('\n')
    const e = tableEdit(text, 0, 0, 'lineUp')!
    const merged = apply(text, { cursor: 0, changes: e.changes.map((c) => ({ ...c, insert: c.insert + c.insert })) })
    expect(merged.split('\n')[1], merged).toMatch(/^\|( *:?-+:? *\|)+$/)
  }
})

// The same, over made-up tables: the columns of a delimiter row grow and shrink in every mix.
test.each(['every row', 'one row'] as const)('two devices lining up any table keep it, each cell once: %s out of line', { timeout: 30_000 }, (kind) => {
  let seed = 1
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n
  const bad: string[] = []
  for (let run = 0; run < 3000; run++) {
    const columns = 1 + random(4), pad = random(2) ? ' ' : ''
    const rows = [0, 1, 2].map((r) => Array.from({ length: columns }, (_, c) => 'abcdefghijkl'[r * 4 + c].repeat(1 + random(14))))
    const delimiter = rows[0].map(() => (random(2) ? ':' : '') + '-'.repeat(2 + random(13)) + (random(2) ? ':' : ''))
    const written = (cells: string[]) => `|${cells.map((c) => pad + c + pad).join('|')}|`
    let text = [rows[0], delimiter, rows[1], rows[2]].map(written).join('\n')
    if (kind === 'one row') { // lined up, then one cell gets shorter
      const lined = tableEdit(text, 0, 0, 'lineUp')
      if (lined) text = apply(text, lined)
      const r = 1 + random(2), c = random(columns)
      const shorter = rows[r][c].slice(0, 1 + random(rows[r][c].length))
      text = text.replace(rows[r][c], shorter)
      rows[r][c] = shorter
    }
    const e = tableEdit(text, 0, 0, 'lineUp')
    if (!e) continue
    const merged = apply(text, { cursor: 0, changes: e.changes.map((c) => ({ ...c, insert: c.insert + c.insert })) })
    const lines = merged.split('\n'), cells = lines.map((l) => l.split('|').slice(1, -1).map((c) => c.trim()))
    const table = lines.length === 4 && /^\|( *:?-+:? *\|)+$/.test(lines[1]) && cells[1].length === columns
    if (!table || [0, 2, 3].some((line, r) => cells[line].join() !== rows[r].join())) bad.push(`${text}\n=>\n${merged}`)
  }
  expect(bad.length, bad[0]).toBe(0)
})

// The delimiter row then has another number of cells than before.
test('two devices adding the same column keep a table, each cell once', () => {
  const dashes = ['--', '---', ':--', '--:', ':--:', '-----']
  const rows = (cells: string[]) => [cells.map((_, c) => 'abc'[c]), cells, cells.map((_, c) => 'ABC'[c].repeat(4))]
  const bad: string[] = []
  const one = dashes.map((d) => [d]), more = (r: string[][]) => r.flatMap((cells) => dashes.map((d) => [...cells, d]))
  for (const cells of [...one, ...more(one), ...more(more(one))]) {
    const text = rows(cells).map((r) => `|${r.join('|')}|`).join('\n')
    for (const action of ['columnLeft', 'columnRight'] as const) {
      for (let c = 0; c < cells.length; c++) {
        const e = tableEdit(text, 1 + 2 * c, 1 + 2 * c, action)!
        const merged = apply(text, { cursor: 0, changes: e.changes.map((c) => ({ ...c, insert: c.insert + c.insert })) })
        const lines = merged.split('\n'), columns = lines.map((l) => l.split('|').length)
        const kept = lines.map((l) => l.split('|').map((c) => c.trim()).filter(Boolean).join()) // the new cells are empty
        const table = lines.length === 3 && /^\|( *:?-+:? *\|)+$/.test(lines[1]) && columns[0] === columns[1]
        if (!table || kept[0] !== rows(cells)[0].join() || kept[2] !== rows(cells)[2].join()) bad.push(`${action} ${c}\n${text}\n=>\n${merged}`)
      }
    }
  }
  expect(bad.length, bad[0]).toBe(0)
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

  test('Tab works on and under a delimiter row that looks like a list item', () => {
    for (const marked of ['a|b\n- | -‸\n1', 'a|b\n- | -\n1‸']) expect(press(editor(marked), 'Tab'), marked).toBe(true)
  })

  test('Enter adds a row, before Markdown gets it', () => {
    const v = editor('| a |\n|---|\n| 1‸ |')
    press(v, 'Enter')
    expect(shown(v)).toBe('| a |\n|---|\n| 1 |\n| ‸ |')
  })

  test('Shift-Enter does what Enter does: a line break would split the row', () => {
    const v = editor('| a |\n|---|\n| 1‸ |')
    press(v, 'Enter', { shiftKey: true })
    expect(shown(v)).toBe('| a |\n|---|\n| 1 |\n| ‸ |')
    press(v, 'Enter', { shiftKey: true }) // an empty last row: out of the table
    expect(shown(v)).toBe('| a |\n|---|\n| 1 |\n\n‸')
    press(v, 'Enter', { shiftKey: true }) // and outside it a line break
    expect(shown(v)).toBe('| a |\n|---|\n| 1 |\n\n\n‸')
  })

  test('with Vim: Shift-Enter adds a row while inserting', () => {
    let view: EditorView
    view = editor('| a |\n|---|\n| 1‸ |', () => !!getCM(view)?.state.vim?.insertMode, vim())
    Vim.handleKey(getCM(view)!, 'i', 'user')
    press(view, 'Enter', { shiftKey: true })
    expect(shown(view)).toBe('| a |\n|---|\n| 1 |\n| ‸ |')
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

  // Counted, not timed, so that a busy machine changes nothing.
  test.each(['- item', '- a | b', 'words', 'a | b', '|1|2|'])('indenting 500 lines at once reads each a few times: %s', async (line) => {
    const v = editor('|a|b|\n|-|-|\n' + (line + '\n').repeat(500) + '\ntext')
    v.dispatch({ selection: { anchor: 0, head: doc(v).length - 6 } })
    const read = vi.spyOn(Text.prototype, 'line')
    indentMore(v)
    move(v, doc(v).length)
    await tick()
    const lines = read.mock.calls.length
    read.mockRestore()
    expect(lines).toBeLessThan(20 * 500)
  })

  test('leaving 100 changed paragraphs reads the note a few times, not once for each', async () => {
    const v = editor('a | b\n\n'.repeat(100) + 'text')
    v.dispatch({ selection: { anchor: 0, head: doc(v).length - 5 } })
    indentMore(v)
    move(v, doc(v).length)
    const looks = vi.spyOn(RegExp.prototype, 'exec')
    await tick()
    const count = looks.mock.calls.length
    looks.mockRestore()
    expect(count).toBeLessThan(100 * 200)
  })

  test('indenting a table and the lines around it lines it up', async () => {
    const v = editor('text\n|a|b|\n- | -\n|1|2|\n|3|4|\n---\n\ntext')
    v.dispatch({ selection: { anchor: 0, head: 32 } })
    indentMore(v)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe('  text\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| 3   | 4   |\n  ---\n\ntext')
  })

  const under = '|a|b|\n|-|-|\n|1|2|\n'
  test.each<[string, string, (v: EditorView) => void]>([
    ['Enter on the blank line under it', under + '‸', (v) => press(v, 'Enter')],
    ['Space there', under + '‸', (v) => type(v, ' ')],
    ['Backspace there', under + '‸\n\ntext', (v) => press(v, 'Backspace')],
    ['Backspace on the second blank line', under + '\n‸', (v) => press(v, 'Backspace')],
    ['deleting the paragraph under it', under + '\npara‸', (v) => v.dispatch({ changes: { from: under.length + 1, to: v.state.doc.length }, userEvent: 'delete.selection' })],
    ['deleting that paragraph with its blank line', under + '\npara‸\n\ntext', (v) => v.dispatch({ changes: { from: under.length - 1, to: under.length + 5 }, userEvent: 'delete.selection' })],
    // A heading or list right under a table was never a row of it.
    ['Enter in front of a heading right under it', under + '‸# H\n\ntext', (v) => press(v, 'Enter')],
    ['Enter in front of a list right under it', under + '‸- x\n\ntext', (v) => press(v, 'Enter')],
    ['erasing a heading right under it', under + '# H‸\n\ntext', (v) => v.dispatch({ changes: { from: under.length, to: under.length + 3 }, userEvent: 'delete.selection' })],
    ['typing a dash right under it and taking it back', under + '‸\n\ntext', (v) => { type(v, '-'); press(v, 'Backspace'); type(v, '\n') }],
  ])('a table nobody edited stays as it is: %s', async (_, marked, act) => {
    const v = editor(marked)
    const before = doc(v)
    act(v)
    expect(doc(v)).not.toBe(before)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toContain(under.trimEnd())
  })

  test('deleting the last row before a blank line lines the table up', async () => {
    const v = editor('|a|\n|-|\n|b|\n|long one‸|\n\ntext')
    v.dispatch({ changes: { from: 12, to: 23 }, userEvent: 'delete.line' })
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe('| a   |\n| --- |\n| b   |\n\ntext')
  })

  test('typing on the line under a table adds a row, which counts', async () => {
    const v = editor('|a|\n|-|\n‸\n\ntext')
    type(v, 'longer')
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe('| a      |\n| ------ |\n| longer |\n\ntext')
  })

  test('after Enter leaves a table, undo takes back only the lining up', async () => {
    const v = editor('|a|\n|-|\n|‸  |')
    v.dispatch({ selection: { anchor: 10 } })
    press(v, 'Enter')
    await tick()
    undo(v)
    expect(doc(v)).toBe('|a|\n|-|\n\n')
  })

  test('typing that was undone does not line up, and can be redone', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    undo(v)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(split(loose).text)
    redo(v)
    expect(doc(v)).toBe(typed)
  })

  test('undoing part of what was typed still lines up', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    move(v, 13) // a step apart
    type(v, 'q')
    undo(v)
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(lined)
  })

  test('closing the pane or switching the note stops the pending line-up', async () => {
    for (const close of [(v: EditorView) => v.destroy(), (v: EditorView) => v.setState(state(loose.replace('‸', '') + '‸', () => true))]) {
      const v = editor(loose)
      type(v, 'xyz')
      move(v, doc(v).length)
      close(v)
      const left = doc(v)
      await tick()
      expect(doc(v)).toBe(left)
    }
  })

  test('the pending line-up follows its table when text is added above', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    const above = 'one\n\ntwo\n\nthree\n\nfour\n\n'
    v.dispatch({ changes: { from: 0, insert: above }, annotations: Mirrored.of(true) })
    move(v, doc(v).length)
    await tick()
    expect(doc(v)).toBe(above + lined)
  })

  test('a change from elsewhere that moves the caret out is not leaving', async () => {
    const v = editor(loose)
    type(v, 'xyz')
    v.dispatch({ selection: { anchor: doc(v).length }, annotations: Mirrored.of(true) })
    await tick()
    expect(doc(v)).toBe(typed)
  })

  test('a redo that moves the caret out is not leaving', async () => {
    const v = editor('|a|b|\n|-|-|\n|1|2|\n\ntext‸')
    type(v, 'Z')
    undo(v)
    v.dispatch({ changes: { from: 13, insert: 'x' }, selection: { anchor: 14 }, userEvent: 'input.type', annotations: Transaction.addToHistory.of(false) })
    redo(v)
    await tick()
    expect(doc(v)).toBe('|a|b|\n|-|-|\n|x1|2|\n\ntextZ')
  })

  test('a selection with one end in the table has not left it', async () => {
    const v = editor('a|b\n-|-\n1‸|2\n\ntext') // without outer pipes, only reading the note tells the rows apart
    type(v, 'xyz')
    v.dispatch({ selection: { anchor: 1, head: doc(v).length }, userEvent: 'select' })
    await tick()
    expect(doc(v)).toBe('a|b\n-|-\n1xyz|2\n\ntext')
  })

  // A drag of text out of a table: one change that edits it and leaves it, with no step in between.
  test('the lining up is an undo step apart from the change that left the table', async () => {
    const v = editor('|a|b|\n|-|-|\n\ntex‸t')
    v.dispatch({ changes: { from: 2, insert: 'xyz' }, selection: { anchor: v.state.doc.length + 3 }, userEvent: 'move.drop' })
    await tick()
    expect(doc(v)).toBe('| axyz | b   |\n| ---- | --- |\n\ntext')
    undo(v)
    expect(doc(v)).toBe('|axyz|b|\n|-|-|\n\ntext')
  })

  test("with Vim: . repeats the typing, not the lining up", async () => {
    let view: EditorView
    view = editor(loose, () => !!getCM(view)?.state.vim?.insertMode, vim())
    const cm = getCM(view)!
    Vim.handleKey(cm, 'i', 'user')
    type(view, 'xyz')
    move(view, doc(view).length)
    await tick()
    expect(doc(view)).toBe(lined)
    Vim.handleKey(cm, '<Esc>', 'user')
    Vim.handleKey(cm, '.', 'user')
    expect(doc(view).replace('xyz', '').length).toBe(lined.length)
    expect(doc(view)).not.toContain('-x')
    expect(doc(view).split('xyz').length).toBe(3)
  })
})
