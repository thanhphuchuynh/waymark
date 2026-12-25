// What Tab does in the editor, and how the editor looks (Settings › Editor).
// The first that wants Tab gets it: the browser just after Esc, Vim, the completion list, a table (tables.ts),
// a list item, and else it is a plain indent.
import { acceptCompletion } from '@codemirror/autocomplete'
import { indentLess, indentMore } from '@codemirror/commands'
import { ensureSyntaxTree, indentUnit, syntaxTree } from '@codemirror/language'
import { countColumn, EditorState, Prec, type Extension, type Line } from '@codemirror/state'
import { EditorView, keymap, ViewPlugin, type Command } from '@codemirror/view'
import { Vim } from '@replit/codemirror-vim'
import type { EditorSettings, LineWidth } from './settings'

// Tab and Ctrl+I are one key to Vim, but the library only knows Ctrl+I.
Vim.map('<Tab>', '<C-i>', 'normal')

type Tree = ReturnType<typeof syntaxTree>
type Node = ReturnType<Tree['resolve']> | null
/** `at` is the column of the marker, `text` that of what follows it: an item goes under this one from there on. */
type Item = { line: Line; lead: string; at: number; text: number }

/** Columns as Markdown counts them: a tab ends at a multiple of 4, whatever the editor shows. */
const columns = (s: string) => countColumn(s, 4)

function itemOn(tree: Tree, line: Line): Item | null {
  const m = /^([ \t]*)([-*+]|\d{1,9}[.)])([ \t]+|$)/.exec(line.text)
  if (!m) return null
  for (let n: Node = tree.resolve(line.from + m[1].length, 1); n; n = n.parent) {
    if (/^(FencedCode|CodeBlock|HorizontalRule)$/.test(n.name)) return null
  }
  const marker = columns(m[1] + m[2]), text = columns(m[0])
  // With nothing behind the marker, or more than 4 spaces, the text starts one space after it.
  return { line, lead: m[1], at: columns(m[1]), text: m[0] === line.text || text > marker + 4 ? marker + 1 : text }
}

/** The item that `item` can go under: the nearest above that isn't further in, unless another block stands between them. */
function itemAbove(state: EditorState, tree: Tree, item: Item): Item | null {
  for (let n = item.line.number - 1; n > 0; n--) {
    const other = itemOn(tree, state.doc.line(n))
    if (!other || other.at > item.at) continue
    let node: Node = tree.resolve(other.line.from + other.lead.length, 1)
    while (node && node.name !== 'ListItem') node = node.parent
    return node && !/\S/.test(state.sliceDoc(node.to, item.line.from)) ? other : null
  }
  return null
}

/** Moves the selected list items one level in or out, all by the same step. false when a selected line isn't an item. */
function moveItems(view: EditorView, out: boolean): boolean {
  const { state } = view, { doc } = state
  const lines = new Map<number, Line>()
  for (const { from, to, empty } of state.selection.ranges) {
    for (let pos = from; pos <= to;) {
      const line = doc.lineAt(pos)
      if (/\S/.test(line.text) && (empty || to > line.from)) lines.set(line.number, line)
      pos = line.to + 1
    }
  }
  if (!lines.size) return false
  const tree = ensureSyntaxTree(state, Math.max(...[...lines.values()].map((l) => l.to)), 200) ?? syntaxTree(state)
  const items: Item[] = []
  for (const line of lines.values()) {
    const item = itemOn(tree, line)
    if (!item) return false
    items.push(item)
  }
  // The outermost one says how far, and the others keep their place under it.
  const top = items.reduce((a, b) => (b.at < a.at ? b : a))
  let lead = top.lead
  if (out) {
    lead = ''
    for (let n = top.line.number - 1; n > 0; n--) {
      const other = itemOn(tree, doc.line(n))
      if (other && other.at < top.at) { lead = other.lead; break }
    }
  } else {
    const above = itemAbove(state, tree, top)
    const unit = state.facet(indentUnit)
    if (above && top.at < above.text) lead = above.lead + (unit === '\t' ? unit : unit.padEnd(above.text - above.at))
  }
  if (lead === top.lead) return true
  const changes = state.changes(items.map((item) => {
    const old = item.lead
    const next = lead + (old.startsWith(top.lead) ? old.slice(top.lead.length) : ' '.repeat(item.at - top.at))
    let same = 0
    while (same < old.length && old[same] === next[same]) same++
    return { from: item.line.from + same, to: item.line.from + old.length, insert: next.slice(same) }
  }))
  view.dispatch({ changes, selection: state.selection.map(changes, 1), scrollIntoView: true, userEvent: out ? 'delete.dedent' : 'input.indent' })
  return true
}

const indent: Command = (view) => {
  const { state } = view
  if (state.selection.ranges.some((r) => !r.empty)) return indentMore(view)
  view.dispatch(state.replaceSelection(state.facet(indentUnit)), { scrollIntoView: true, userEvent: 'input.indent' })
  return true
}

/** Not `completionStatus`: while the list waits for new titles it is on screen, but not "active". */
const listOpen = (view: EditorView) => !!view.dom.querySelector('.cm-tooltip-autocomplete')

/**
 * CodeMirror leaves keys alone while an input method composes, and in WebKit the one that ends the word:
 * the browser would take that Tab to leave, and the next letters would go elsewhere.
 * ponytail: a Tab that ends a word does nothing else. Run it with `runScopeHandlers` if Linux shows it's safe.
 */
const stayWhileComposing = ViewPlugin.define((view) => {
  let ended = 0
  const end = () => { ended = Date.now() }
  const key = (e: KeyboardEvent) => {
    if (e.key === 'Tab' && (view.compositionStarted || Date.now() - ended < 100)) e.preventDefault()
  }
  // One level up, so CodeMirror has had the key first.
  view.scrollDOM.addEventListener('compositionend', end)
  view.scrollDOM.addEventListener('keydown', key)
  return {
    destroy() {
      view.scrollDOM.removeEventListener('compositionend', end)
      view.scrollDOM.removeEventListener('keydown', key)
    },
  }
})

/** Tab and ⇧Tab. Goes after `tableEditing`. `typing`: false while Vim isn't inserting. */
export function tabKeys(typing: () => boolean): Extension {
  const inList = (accept: boolean): Command => (view) => {
    if (!typing() || view.compositionStarted || !listOpen(view)) return false
    if (accept) acceptCompletion(view)
    return true
  }
  // Always taken: only Esc, then Tab leaves the editor.
  const move = (out: boolean): Command => (view) => {
    if (typing() && !view.compositionStarted && !moveItems(view, out)) (out ? indentLess : indent)(view)
    return true
  }
  return [
    // An observer, because Vim takes the Esc that CodeMirror waits for.
    EditorView.domEventObservers({
      keydown: (e, view) => { if (e.keyCode === 27 && !listOpen(view)) view.setTabFocusMode(2000) },
    }),
    stayWhileComposing,
    Prec.highest(keymap.of([{ key: 'Tab', run: inList(true), shift: inList(false) }])),
    keymap.of([{ key: 'Tab', run: move(false), shift: move(true) }]),
  ]
}

const WIDTHS: Record<LineWidth, string> = { narrow: '72ch', wide: '100ch', full: 'none' }

export const editorLook = (e: EditorSettings): Extension => [
  EditorView.theme({
    '&': { fontSize: `${e.fontSize}px` },
    '.cm-content': { maxWidth: WIDTHS[e.lineWidth] },
    ...(!e.lineNumbers && { '.cm-gutters': { display: 'none' } }),
  }),
  EditorState.tabSize.of(e.tabSize),
  indentUnit.of(e.useSpaces ? ' '.repeat(e.tabSize) : '\t'),
  EditorView.contentAttributes.of({ spellcheck: String(e.spellCheck) }),
]
