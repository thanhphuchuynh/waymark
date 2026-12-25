// @vitest-environment jsdom
import { autocompletion, completionStatus, startCompletion } from '@codemirror/autocomplete'
import { undo } from '@codemirror/commands'
import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
import { EditorState, type Extension } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { editorLook, tabKeys } from './editorKeys'
import { renderMarkdown } from './render'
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
      extensions: [withVim ? vim() : [], basicSetup, tableEditing(typing), tabKeys(typing), markdown({ base: markdownLanguage }), editorLook({ ...DEFAULTS.editor, ...look }), extra],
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
/** The list items as the app's preview shows them, each by the first word of its text. */
const preview = (text: string) => {
  const root = document.createElement('div')
  root.innerHTML = renderMarkdown(text)
  const word = (li: Element) => /\w+/.exec(li.textContent!)![0]
  return [...root.querySelectorAll('li')].map((li) => {
    const list = li.parentElement!
    const number = list instanceof HTMLOListElement ? list.start + [...list.children].indexOf(li) : null
    const items: string[] = []
    for (let e: Element | null = li; e; e = e.parentElement!.closest('li')) items.unshift(word(e))
    return { word: word(li), number, first: !li.previousElementSibling, items }
  })
}

describe('list items', () => {
  test.each<[string, string, Partial<EditorSettings>?]>([
    ['- a\n- b', '- a\n  - b'],
    ['1. a\n2. b', '1. a\n   1. b'],
    ['- [ ] a\n- [ ] b', '- [ ] a\n  - [ ] b'],
    ['10) a\n11) b', '10) a\n    1) b'],
    ['- a\n- b', '- a\n    - b', { tabSize: 4 }],
    ['1. a\n2. b', '1. a\n    1. b', { tabSize: 4 }],
    ['- a\n- b', '- a\n\t- b', { useSpaces: false }],
    ['1. a\n2. b', '1. a\n\t1. b', { useSpaces: false }],
    ['- a\n  - x\n- b', '- a\n  - x\n  - b'],
    ['- a\n  - x\n- b', '- a\n  - x\n  - b', { tabSize: 4 }], // beside x, not under it
    ['- a\n\t- x\n\t- b', '- a\n\t- x\n\t\t- b', { useSpaces: false }],
    ['- a\n\n  more\n\n- b', '- a\n\n  more\n\n  - b'],
    ['-   a\n- b', '-   a\n    - b'],
    ['100. a\n101. b', '100. a\n\t\t1. b', { useSpaces: false }], // one tab isn't enough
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

  test.each([[' - a\n- b‸', ' - a\n   - b‸'], [' 9. a\n10. b‸', ' 9. a\n    1. b‸']])('an item goes under one that starts further in: %j', (before, after) => {
    const v = editor(before)
    tab(v)
    expect(shown(v)).toBe(after)
  })

  test('Shift+Tab goes to the indent of the item it is under', () => {
    const v = editor('- a\n   - b\n      - c‸')
    back(v)
    expect(shown(v)).toBe('- a\n   - b\n   - c‸')
    back(v)
    expect(shown(v)).toBe('- a\n   - b\n- c‸')
    expect(back(v)).toBe(true)
    expect(shown(v)).toBe('- a\n   - b\n- c‸')
  })

  test.each<[string, Partial<EditorSettings>]>([['spaces', { tabSize: 4 }], ['tabs', { useSpaces: false }]])('an item takes its whole block along, and nothing else moves: %s', (_, look) => {
    const lines = (...l: [number, string][]) => l.map(([n, t]) => (t ? (look.useSpaces === false ? '\t' : '    ').repeat(n) + t : '')).join('\n')
    const rest: [number, string][] = [[0, '- d'], [0, ''], [0, 'text']]
    const flat = lines([0, '- a'], [0, '- b'], [1, 'wrapped'], [0, ''], [1, 'para'], [0, ''], [1, '- c'], [1, '```'], [2, 'code'], [1, '```'], ...rest)
    const nested = lines([0, '- a'], [1, '- b'], [2, 'wrapped'], [0, ''], [2, 'para'], [0, ''], [2, '- c'], [2, '```'], [3, 'code'], [2, '```'], ...rest)
    const v = editor(flat.replace('- b', '- b‸'), look)
    tab(v)
    expect(shown(v)).toBe(nested.replace('- b', '- b‸'))
    undo(v)
    expect(doc(v)).toBe(flat)
    const w = editor(nested.replace('- b', '- b‸'), look)
    back(w)
    expect(shown(w)).toBe(flat.replace('- b', '- b‸'))
  })

  test('a tab in a code block stays a tab', () => {
    const v = editor('- a\n- b‸\n  ```\n  all:\n  \tmake\n  ```\n')
    tab(v)
    expect(shown(v)).toBe('- a\n  - b‸\n    ```\n    all:\n    \tmake\n    ```\n')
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

  test('each selected item takes its own step: a sub-item that is as deep as it can go stays', () => {
    const v = editor('- a\n    - ‸b\n- c‸', { tabSize: 4 })
    tab(v)
    expect(doc(v)).toBe('- a\n    - b\n    - c')
    back(v)
    expect(doc(v)).toBe('- a\n- b\n- c')
  })

  test.each([
    // Tab
    ['tab', '1. a\n‸2. b\n3. c‸\n4. d', '1. a\n   1. b\n   2. c\n4. d'],
    ['tab', '1. a\n   1. x\n2. b‸', '1. a\n   1. x\n   2. b'],
    ['tab', '1. a\n   - x\n2. b‸', '1. a\n   - x\n   1. b'],
    ['tab', '1. a\n   1) x\n2. b‸', '1. a\n   1) x\n   1. b'],
    ['tab', '1. a\n   1. x\n\n   para\n2. b‸', '1. a\n   1. x\n\n   para\n   1. b'],
    ['tab', '1. a\n‸2. b\n   1. x\n   2. y\n3. c‸', '1. a\n   1. b\n      1. x\n      2. y\n   2. c'],
    ['tab', '1. a\n‸5. b\n2. c‸', '1. a\n   1. b\n   2. c'],
    ['tab', '9. a\n10. b‸\n    - c', '9. a\n   1. b\n      - c'],
    // Shift+Tab
    ['back', '9. a\n   1. b‸\n      - c', '9. a\n10. b\n    - c'],
    ['back', '1. a\n   ‸1. b\n   2. c‸\n5. d', '1. a\n2. b\n3. c\n5. d'],
    ['back', '- a\n  1. x\n  2. b‸', '- a\n  1. x\n2. b'],
    ['back', '1) a\n   1. x\n   2. b‸', '1) a\n   1. x\n1. b'],
    ['back', '  5. a‸\n  6. b', '5. a\n  6. b'],
    // Shift+Tab: the numbered items that end up under it are a new list there
    ['back', '1. a\n   1. b‸\n   2. c\n   3. d', '1. a\n2. b\n   1. c\n   2. d'],
    ['back', '1. a\n   ‸1. b\n   2. c‸\n   3. d', '1. a\n2. b\n3. c\n   1. d'],
    ['back', '1. a\n   1. b‸\n\n   2. c', '1. a\n2. b\n\n   1. c'],
    ['back', '1. a\n   1. b‸\n      1. p\n      2. q\n   2. c\n   3. d', '1. a\n2. b\n   1. p\n   2. q\n   3. c\n   4. d'],
    ['back', '1. a\n   1. b‸\n      - q\n   2. c', '1. a\n2. b\n   - q\n   1. c'],
    ['back', '1. a\n   1. b‸\n      1) q\n   2. c', '1. a\n2. b\n   1) q\n   1. c'],
    ['back', '1. a\n\n   9. b‸\n   10. c\n       - x\n\n       para\n   11. d', '1. a\n\n2. b\n   1. c\n      - x\n\n      para\n   2. d'],
    ['back', '1. a\n   1. b‸\n\n      9. q\n   2. c\n      - x', '1. a\n2. b\n\n   9. q\n   10. c\n       - x'],
    ['back', '1. a\n   - b‸\n   2. c\n   3. d', '1. a\n- b\n   1. c\n   2. d'],
    ['back', '   1. a‸\n   2. b', '1. a\n   1. b'],
    ['back', '- a\n  1. b‸\n  2. c', '- a\n1. b\n  2. c'], // beside it, not under it
    ['back', '1. a\n   1. b‸\n   - c\n   - d', '1. a\n2. b\n   - c\n   - d'],
  ])('numbers, %s: %j', (key, before, after) => {
    const v = editor(before)
    ;(key === 'tab' ? tab : back)(v)
    expect(doc(v)).toBe(after)
    expect(preview(after).map((i) => i.word)).toEqual(preview(before.split('‸').join('')).map((i) => i.word))
  })

  test('with the whole list selected, Shift+Tab brings back what Tab did', () => {
    const flat = '1. a\n   wrapped\n\n   para\n2. b\n   - x\n3. c'
    const v = editor(`‸${flat}‸`)
    tab(v)
    expect(doc(v)).toBe('1. a\n   wrapped\n\n   para\n   1. b\n      - x\n   2. c')
    back(v)
    expect(doc(v)).toBe(flat)
    back(v)
    expect(doc(v)).toBe('1. a\n   wrapped\n\n   para\n2. b\n- x\n3. c')
  })

  test('with a line outside the list among them, every line gets the plain indent', () => {
    const v = editor('1. a\n‸2. b\n\ntext‸')
    tab(v)
    expect(doc(v)).toBe('1. a\n  2. b\n  \n  text')
    back(v)
    expect(doc(v)).toBe('1. a\n2. b\n\ntext')
  })

  test('a dash in a code block is text', () => {
    const v = editor('```\n- a\n- b‸\n```')
    tab(v)
    expect(shown(v)).toBe('```\n- a\n- b  ‸\n```')
  })

  test.each([['He was born in\n1984. That was all‸', 'He was born in\n1984. That was all  ‸'], ['- a\n5) x‸', '- a\n5) x  ‸']])('so is a line that only looks like an item: %j', (before, after) => {
    const v = editor(before)
    expect(tab(v)).toBe(true)
    expect(shown(v)).toBe(after)
  })

  /** Every word with what holds it: the kind of block, and the first words of the items around it, outermost first. */
  const outline = (text: string) => {
    const tree = markdownLanguage.parser.parse(text)
    return [...text.matchAll(/[a-z]+\d+/g)].map((m) => {
      const items: string[] = []
      let kind = ''
      for (let n: ReturnType<typeof tree.resolve> | null = tree.resolve(m.index, 1); n; n = n.parent) {
        if (n.name === 'ListItem') items.unshift(/[a-z]+\d+/.exec(text.slice(n.from))![0])
        else if (!items.length && /^(Paragraph|FencedCode|CodeBlock)$/.test(n.name)) kind = n.name
      }
      return { word: m[0], kind, items }
    })
  }

  test('any item of any list moves one level with all it holds, and no text is lost', () => {
    // Without the rest of the setup, and with each look made once: this makes hundreds of editors.
    const looks = ([2, 4] as const).flatMap((tabSize) => [true, false].map((useSpaces) => {
      const look = { tabSize, useSpaces }
      return { look, extensions: [tabKeys(() => true), markdown({ base: markdownLanguage }), editorLook({ ...DEFAULTS.editor, ...look })] }
    }))
    let seed = 7
    const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n
    const wrong: string[] = []
    let nested = 0, out = 0
    for (let run = 0; run < 400; run++) {
      const { look, extensions } = looks[random(4)]
      let words = 0
      const lines: string[] = []
      const list = (lead: string, depth: number) => {
        const kind = ['-', '*', '.', ')'][random(4)]
        let number = 1 + random(11)
        for (let i = 1 + random(3); i > 0; i--) {
          const marker = kind < '.' && kind !== ')' ? kind : `${number++}${kind}`
          lines.push(`${lead}${marker} item${words++}`)
          const width = marker.length + 1
          const inside = lead + (look.useSpaces ? ' '.repeat(Math.max(width, look.tabSize)) : '\t')
          if (!random(4)) lines.push(`${inside}wrapped${words++}`)
          if (!random(5)) lines.push('', `${inside}para${words++}`)
          if (!random(6)) lines.push('', `${inside}\`\`\``, `${inside}\tcode${words++}`, `${inside}\`\`\``)
          if (depth < 3 && random(5) < 2) { lines.push(''); list(inside, depth + 1) }
          if (!random(5)) lines.push('')
        }
      }
      list('', 0)
      const text = lines.join('\n')
      const before = outline(text)
      const word = `item${random(words)}`
      const me = before.find((w) => w.word === word)
      if (!me) continue
      const at = text.indexOf(word + '\n') < 0 ? text.length - word.length : text.indexOf(word + '\n')
      const above = before.filter((w) => w.word.startsWith('item') && w.word !== word && w.items.length === me.items.length
        && w.items.slice(0, -1).join() === me.items.slice(0, -1).join() && text.indexOf(w.word) < at).pop()
      for (const key of [tab, back]) {
        const v = new EditorView({ state: EditorState.create({ doc: text, selection: { anchor: at }, extensions }) })
        key(v)
        const after = outline(doc(v))
        const bare = (s: string) => s.replace(/\d+(?=[.)] )/g, '').replace(/[ \t]/g, '')
        const mine = (w: { items: string[] }) => w.items.includes(word)
        // Where the item's own part starts: under the item above, or one level out.
        const level = me.items.length - 1
        const path = key === tab ? [...me.items.slice(0, level), ...(above && key === tab ? [above.word] : [])] : me.items.slice(0, Math.max(0, level - 1))
        const want = before.map((w) => (mine(w) ? { ...w, items: [...path, ...w.items.slice(level)] } : w))
        // Shift+Tab leaves what comes after the item where it stands, so it can end up under it.
        const last = key === tab ? want.length : before.map(mine).lastIndexOf(true) + 1
        const same = JSON.stringify(after.slice(0, last)) === JSON.stringify(want.slice(0, last))
        // The preview reads some numbers differently: there too every item stays one,
        // and what now follows under the moved item counts from 1, or on from the item's own last one.
        const was = preview(text), seen = preview(doc(v))
        const under = (l: typeof seen) => l.filter((i) => i.items[i.items.length - 2] === word)
        const own = under(was).map((i) => i.word)
        const written = (w: string) => +(new RegExp(`(\\d+)[.)] ${w}(?!\\d)`).exec(doc(v))?.[1] ?? 0)
        const listed = seen.map((i) => i.word).join() === was.map((i) => i.word).join() && (key === tab || under(seen).every((i) =>
          i.number === null || own.includes(i.word) || (i.number === written(i.word) && (!i.first || i.number === 1))))
        if (!same || !listed || bare(doc(v)) !== bare(text)) wrong.push(`${key === tab ? 'Tab' : 'Shift+Tab'} on ${word}, ${JSON.stringify(look)}\n${text}\n=>\n${doc(v)}`)
        if (doc(v) !== text) key === tab ? nested++ : out++
        v.destroy()
      }
    }
    expect(wrong.length, wrong[0]).toBe(0)
    expect(Math.min(nested, out)).toBeGreaterThan(50)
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

test('a selection that reaches into a table changes nothing in the table', () => {
  const v = editor('‸text\n\n| a | b |\n|---|---|\n| 1‸ | 2 |', { tabSize: 4 })
  tab(v)
  expect(doc(v)).toBe('    text\n    \n| a | b |\n|---|---|\n| 1 | 2 |')
})

test('in a read-only editor Tab changes nothing and is not taken', () => {
  const v = editor('- a\n- b‸', {}, EditorState.readOnly.of(true))
  expect(tab(v)).toBe(false)
  expect(back(v)).toBe(false)
  expect(doc(v)).toBe('- a\n- b')
})

test("Ctrl+M doesn't hand Tab to the browser", () => {
  const v = editor('text‸')
  press(v, 'm', 77, { ctrlKey: true })
  press(v, 'M', 77, { shiftKey: true, altKey: true }) // the same on a Mac
  expect(tab(v)).toBe(true)
})

test("Vim's . repeats the typing, not the indent of a list item", () => {
  const v = editor('- a\n- b‸\n- c', {}, [], true)
  const vimKeys = (...keys: string[]) => keys.forEach((k) => Vim.handleKey(getCM(v)!, k, 'user'))
  vimKeys('A')
  tab(v)
  const at = v.state.selection.main.head
  v.dispatch({ changes: { from: at, insert: 'x' }, selection: { anchor: at + 1 }, userEvent: 'input.type' })
  vimKeys('<Esc>', 'j', '.')
  expect(doc(v)).toBe('- a\n  - bx\n- cx')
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

  test('not when the Esc had something else to do', () => {
    const v = editor('one‸ one')
    press(v, 'f', 70, { ctrlKey: true })
    expect(v.dom.querySelector('.cm-search')).toBeTruthy()
    esc(v)
    expect(v.dom.querySelector('.cm-search')).toBeNull()
    expect(tab(v)).toBe(true)
    v.dispatch({ selection: { anchor: 0, head: 3 } })
    esc(v)
    expect(tab(v)).toBe(true)
    esc(v)
    expect(tab(v)).toBe(false)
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
