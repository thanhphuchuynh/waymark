// What Tab does in the editor, and how the editor looks (Settings › Editor).
// The first that wants Tab gets it: the browser just after Esc, Vim, the completion list, a table (tables.ts),
// a list item, and else it is a plain indent.
import { acceptCompletion } from '@codemirror/autocomplete'
import { ensureSyntaxTree, getIndentUnit, indentString, indentUnit, syntaxTree } from '@codemirror/language'
import { countColumn, EditorState, Prec, type Extension, type Line, type Text } from '@codemirror/state'
import { EditorView, keymap, ViewPlugin, type Command } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import type { EditorSettings, LineWidth } from './settings'

// Tab and Ctrl+I are one key to Vim, but the library only knows Ctrl+I.
Vim.map('<Tab>', '<C-i>', 'normal')

type Tree = ReturnType<typeof syntaxTree>
type Node = ReturnType<Tree['resolve']>
/** Where a list item's marker is, what stands before it, the marker, and the space behind it (null when the line ends there). */
type Item = { from: number; lead: string; mark: string; gap: string | null }

/** Columns as Markdown counts them: a tab ends at a multiple of 4, whatever the editor shows. */
const columns = (s: string) => countColumn(s, 4)
const leadOf = (line: Line) => /^[ \t]*/.exec(line.text)![0]

function up(node: Node | null, name: RegExp): Node | null {
  while (node && !name.test(node.name)) node = node.parent
  return node
}

/** Where the marker is: the node itself can start with the spaces before it. */
const start = (item: Node) => item.getChild('ListMark')!.from

function read(doc: Text, item: Node): Item {
  const from = start(item), line = doc.lineAt(from), before = line.text.slice(0, from - line.from)
  const [, mark, gap, rest] = /^([-*+]|\d+[.)])([ \t]*)(.*)/.exec(line.text.slice(before.length))!
  // In `- - b` the second item has no indent of its own.
  return { from, lead: /\S/.test(before) ? ' '.repeat(columns(before)) : before, mark, gap: rest ? gap : null }
}

/** The column an item's text starts at, and all it holds: one after the marker when there is no text, or more than 4 spaces. */
function textColumn({ lead, mark, gap }: Item): number {
  const marker = columns(lead + mark), text = columns(lead + mark + (gap ?? ''))
  return gap === null || text > marker + 4 ? marker + 1 : text
}

/** The item right before this one, also when the kind of marker changes between them. */
function itemBefore(item: Node): Node | null {
  const list = item.parent!.prevSibling
  return item.prevSibling ?? (list && /List$/.test(list.name) ? list.lastChild : null)
}
function itemAfter(item: Node): Node | null {
  const list = item.parent!.nextSibling
  return item.nextSibling ?? (list && /List$/.test(list.name) ? list.firstChild : null)
}
/** The last item under this one, if nothing comes after it there. */
function lastItem(item: Node): Node | null {
  const list = item.lastChild
  return list && /List$/.test(list.name) ? list.lastChild : null
}

/** The marker of an item that comes right after `before` in a list: null for the first one there. */
function markAfter(before: string | null, mark: string, out: boolean): string {
  if (!/\d/.test(mark)) return mark
  const kind = mark.slice(-1)
  if (!before || !/\d/.test(before)) return out ? mark : `1${kind}`
  return `${before.slice(-1) === kind ? Math.min(parseInt(before) + 1, 999_999_999) : 1}${kind}`
}

function selectedLines({ doc, selection }: EditorState): Line[] {
  const lines = new Map<number, Line>()
  for (const { from, to, empty } of selection.ranges) {
    for (let pos = from; pos <= to;) {
      const line = doc.lineAt(pos)
      if (empty || to > line.from) lines.set(line.number, line)
      pos = line.to + 1
    }
  }
  return [...lines.values()]
}

/** The parsed text, down to where the block at `line` must have ended: a line at the margin after a blank one. */
function parsed(state: EditorState, line: Line): Tree {
  const { doc } = state
  while (line.number < doc.lines) {
    const next = doc.line(line.number + 1)
    if (!/\S/.test(line.text) && /^\S/.test(next.text)) break
    line = next
  }
  return ensureSyntaxTree(state, line.to, 1000) ?? syntaxTree(state)
}

/** Another indent for a line, touching only what differs. */
function indented(line: Line, next: string) {
  const old = leadOf(line)
  let same = 0
  while (same < old.length && old[same] === next[same]) same++
  return { from: line.from + same, to: line.from + old.length, insert: next.slice(same) }
}

/** Moves the selected list items one level in or out, each with all it holds. false when a selected line isn't in one of them. */
function moveItems(view: EditorView, out: boolean): boolean {
  const { state } = view, { doc } = state
  const lines = selectedLines(state).filter((l) => /\S/.test(l.text))
  if (!lines.length) return false
  const tree = parsed(state, lines[lines.length - 1])
  const nodes: Node[] = []
  let end = 0, margin = 0
  for (const line of lines) {
    if (line.from < end) continue // comes along
    const mark = tree.resolve(line.from + leadOf(line).length, 1), node = mark.parent!
    if (mark.name !== 'ListMark') {
      if (line.from < margin) continue
      return false
    }
    // An item at the margin can't go further out, but the selected ones in it can.
    if (out && !leadOf(line) && !up(node.parent, /^ListItem$/)) margin = node.to
    else {
      nodes.push(node)
      end = node.to
    }
  }
  const chosen = new Set(nodes.map(start))

  const unit = state.facet(indentUnit)
  const pad = (n: number) => (unit === '\t' ? '\t'.repeat(n >> 2) + ' '.repeat(n & 3) : ' '.repeat(n))
  // The items as they are after the move, by where they stood; moving out, the last one that came after each item.
  const moved = new Map<number, Item>()
  /** Where an item goes: its new indent, and the item it then comes right after. null when it can't go anywhere. */
  const target = (node: Node): { lead: string; before: Item | null } | null => {
    if (out) {
      const outer = up(node.parent, /^ListItem$/)
      if (!outer) return { lead: '', before: null }
      return { lead: read(doc, outer).lead, before: moved.get(start(outer)) ?? read(doc, outer) }
    }
    const above = itemBefore(node)
    if (!above) return null
    const beside = moved.get(start(above))
    if (beside) return { lead: beside.lead, before: beside }
    // Where the item above already holds a list at its end, the new one goes on with it.
    let last = lastItem(above)
    while (last && moved.has(start(last))) last = itemBefore(last)
    if (last) return { lead: read(doc, last).lead, before: read(doc, last) }
    const over = read(doc, above), text = textColumn(over)
    let lead = over.lead + (unit === '\t' ? unit : unit.padEnd(text - columns(over.lead)))
    while (columns(lead) < text) lead += unit
    return { lead, before: null }
  }

  const changes: { from: number; to: number; insert: string }[] = []
  /** Gives an item its new indent and marker, and moves all it holds by as much as its text moves. */
  const put = (node: Node, item: Item, now: Item) => {
    if (now.lead === item.lead && now.mark === item.mark) return
    const step = textColumn(now) - textColumn(item)
    const first = doc.lineAt(item.from)
    changes.push(indented(first, now.lead))
    if (now.mark !== item.mark) changes.push({ from: item.from, to: item.from + item.mark.length, insert: now.mark })
    for (let n = first.number + 1; n <= doc.lineAt(node.to).number; n++) {
      const line = doc.line(n), lead = leadOf(line)
      if (lead === line.text) continue
      let column = columns(lead)
      // What is in front of a line in a code block belongs to the code, from this column on: a tab there stays a tab.
      const code = up(tree.resolve(line.from + lead.length, 1), /^(FencedCode|CodeBlock)$/)
      if (code && (code.name === 'CodeBlock' || code.from < line.from)) {
        column = Math.min(column, textColumn(read(doc, up(code, /^ListItem$/)!)) + (code.name === 'CodeBlock' ? 4 : 0))
      }
      let cut = 0
      while (columns(lead.slice(0, cut)) < column) cut++
      changes.push(indented(line, pad(Math.max(0, columns(lead.slice(0, cut)) + step)) + lead.slice(cut)))
    }
  }
  /**
   * The numbered items after one that moved out can end up under it. They are a new list there, and right under
   * a line of text only a 1 starts one: they count from 1, or on from the last item that is there already.
   */
  const recount = (node: Node, item: Item, now: Item) => {
    let next = itemAfter(node), before: string | null = null
    if (!next) return
    const column = columns(read(doc, next).lead)
    for (let last = lastItem(node); last; last = lastItem(last)) {
      const it = read(doc, last)
      before = it.mark
      if (textColumn(it) + textColumn(now) - textColumn(item) > column) break
      before = null // further in still
    }
    for (; next && !chosen.has(start(next)); next = next.nextSibling) {
      const old = read(doc, next)
      if (columns(old.lead) < textColumn(now)) return // beside it
      before = markAfter(before, old.mark, false)
      put(next, old, { ...old, mark: before })
    }
  }

  for (const node of nodes) {
    const item = read(doc, node), to = target(node)
    if (!to) continue
    const now = { ...item, lead: to.lead, mark: markAfter(to.before && to.before.mark, item.mark, out) }
    const outer = up(node.parent, /^ListItem$/)
    if (!out) moved.set(item.from, now)
    else if (outer) moved.set(start(outer), now)
    put(node, item, now)
    if (out) recount(node, item, now)
  }
  if (changes.length) apply(view, changes, out)
  return true
}

/** The plain indent. The rows of a table keep theirs: 4 spaces would make them code. */
function indentLines(view: EditorView, out: boolean) {
  const { state } = view
  const unit = state.facet(indentUnit)
  if (!out && state.selection.ranges.every((r) => r.empty)) {
    return view.dispatch(state.replaceSelection(unit), { scrollIntoView: true, userEvent: 'input.indent' })
  }
  const lines = selectedLines(state)
  const tree = parsed(state, lines[lines.length - 1])
  apply(view, lines.filter((l) => !up(tree.resolve(l.from + leadOf(l).length, 1), /^Table$/)).map((line) => {
    const lead = leadOf(line)
    return indented(line, out ? indentString(state, Math.max(0, countColumn(lead, state.tabSize) - getIndentUnit(state))) : lead + unit)
  }), out)
}

function apply(view: EditorView, specs: { from: number; to: number; insert: string }[], out: boolean) {
  const changes = view.state.changes(specs)
  // Vim records what changes while it inserts, for `.`: this isn't typing, so it looks away as it does while replaying.
  const macro = Vim.getVimGlobalState_().macroModeState
  const playing = macro.isPlaying
  macro.isPlaying = true
  try {
    view.dispatch({ changes, selection: view.state.selection.map(changes, 1), scrollIntoView: true, userEvent: out ? 'delete.dedent' : 'input.indent' })
  } finally {
    macro.isPlaying = playing
  }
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
    if (view.state.readOnly) return false
    if (typing() && !view.compositionStarted && !moveItems(view, out)) indentLines(view, out)
    return true
  }
  return [
    // CodeMirror counts an Esc that nothing else took. Vim takes them all, so with Vim this does it.
    EditorView.domEventObservers({
      keydown: (e, view) => { if (e.keyCode === 27 && getCM(view) && !listOpen(view)) view.setTabFocusMode(2000) },
    }),
    stayWhileComposing,
    Prec.highest(keymap.of([{ key: 'Tab', run: inList(true), shift: inList(false) }])),
    // CodeMirror's switch that gives Tab to the browser until it is pressed again. Nothing on screen would say so.
    Prec.high(keymap.of([{ key: 'Ctrl-m', mac: 'Shift-Alt-m', run: () => true }])),
    keymap.of([{ key: 'Tab', run: move(false), shift: move(true) }]),
  ]
}

const WIDTHS: Record<LineWidth, string> = { narrow: '72ch', wide: '100ch', full: '100%' }

export const editorLook = (e: EditorSettings): Extension => [
  EditorView.theme({
    '&': { fontSize: `${e.fontSize}px` },
    // The lines keep the full width, so that a click beside the text is still in the editor. 6px is their left padding.
    '.cm-line': { paddingRight: `max(2px, calc(100% - 6px - ${WIDTHS[e.lineWidth]}))` },
    ...(!e.lineNumbers && { '.cm-gutters': { display: 'none' } }),
  }),
  EditorState.tabSize.of(e.tabSize),
  indentUnit.of(e.useSpaces ? ' '.repeat(e.tabSize) : '\t'),
  EditorView.contentAttributes.of({ spellcheck: String(e.spellCheck) }),
]
