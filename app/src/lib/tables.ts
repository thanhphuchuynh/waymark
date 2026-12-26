// Tables in the Markdown source: keys, commands and lining up. The rules are those of the Mac and iPhone app
// (TableCommands.swift and NoteBlocks.swift), held to them by the cases in test/cases/table-commands.json.
import { completionStatus } from '@codemirror/autocomplete'
import { insertNewline, isolateHistory, undoDepth } from '@codemirror/commands'
import { Annotation, Prec, type Extension, type Text, type Transaction } from '@codemirror/state'
import { EditorView, keymap, ViewPlugin, type ViewUpdate } from '@codemirror/view'
import { Vim } from '@replit/codemirror-vim'

/** A change that was made elsewhere (another pane, device or agent): not this person's editing. */
export const Mirrored = Annotation.define<boolean>()

export type TableAction = 'nextCell' | 'previousCell' | 'newRow' | 'insertTable' | 'rowAbove' | 'rowBelow' | 'columnLeft' | 'columnRight'
  | 'alignLeft' | 'alignCenter' | 'alignRight' | 'deleteRow' | 'deleteColumn' | 'lineUp'
type Change = { from: number; to: number; insert: string }
export type TableEdit = { changes: Change[]; cursor: number }
type Align = 'none' | 'left' | 'center' | 'right'
type Line = { from: number; text: string }
type Span = { from: number; to: number }
type Table = { from: number; to: number; lines: Line[]; aligns: Align[] } // lines: header, delimiter, body

// The next three are marked's (GFM) rules, so every platform finds the same tables.
const DELIMITER = /^ {0,3}(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?$/
const LIST_ITEM = /^ {0,3}(?:[*+-]|\d{1,9}[.)])(?:[ \t]|$)/
/** A line that starts another block: it ends a table, and can't be a table's header. */
const OTHER_BLOCK = new RegExp(
  '^(?: {0,3}(?:(?:-[ \\t]*){3,}|(?:_[ \\t]*){3,}|(?:\\*[ \\t]*){3,})$| {0,3}#{1,6}(?:[ \\t]|$)| {0,3}>'
  + '|(?: {4}| {0,3}\\t).| {0,3}(?:`{3,}[^`]*$|~~~)| {0,3}(?:[*+-]|\\d{1,9}[.)])(?:[ \\t]|$)'
  + '| {0,3}</?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|meta|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:[ \\t]+|/?>|$)'
  + '| {0,3}<(?:(?:script|pre|style|textarea)(?:[\\s>]|$)|!--|\\?|![A-Z]|!\\[CDATA\\[))', 'i')
const FENCE = /^( {0,3})(`{3,}|~{3,})[ \t]*([\w+#.-]*)/

const isBlank = (s: string) => /^\p{White_Space}*$/u.test(s)

/** The lines of a note, as NSString splits them. */
function linesOf(text: string): Line[] {
  const out: Line[] = []
  const breaks = /\r\n|[\n\r\u2028\u2029\u0085]/g
  let from = 0
  for (let m; (m = breaks.exec(text)); from = breaks.lastIndex) out.push({ from, text: text.slice(from, m.index) })
  if (from < text.length) out.push({ from, text: text.slice(from) })
  return out
}

/** A line's cells: split at pipes without a backslash, the blank ends beside outer pipes dropped, trimmed. */
function cellsOf(line: string): Span[] {
  const cuts = [-1, ...pipes(line), line.length]
  const parts = cuts.slice(1).map((to, i) => ({ from: cuts[i] + 1, to }))
  const blank = (p: Span) => isBlank(line.slice(p.from, p.to))
  if (parts.length && blank(parts[0])) parts.shift()
  if (parts.length && blank(parts[parts.length - 1])) parts.pop()
  return parts.map((p) => {
    const s = line.slice(p.from, p.to)
    const a = p.from + s.length - s.replace(/^\p{White_Space}+/u, '').length
    const b = p.from + s.replace(/(?<!\p{White_Space})\p{White_Space}+$/u, '').length
    // An empty cell: one space after its opening pipe.
    const empty = p.from + Math.min(1, p.to - p.from)
    return blank(p) ? { from: empty, to: empty } : { from: a, to: b }
  })
}

/** The tables of a note, in order: at the top level only, not in a list, a quote, a fence or a `$$` block. */
function tablesOf(text: string): Table[] {
  const lines = linesOf(text)
  const out: Table[] = []
  const fenceOf = (l: string) => {
    const m = FENCE.exec(l)
    if (!m) return null
    const rest = l.slice(m[1].length + m[2].length)
    if (m[2][0] === '`' && rest.includes('`')) return null
    return { marker: m[2], bare: /^[ \t]*$/.test(rest) }
  }
  const isDelimiter = (l: string) => /^[ \t]{0,3}[|:-]/.test(l) && DELIMITER.test(l) && /[|:]/.test(l)
  let inside: 'none' | 'quote' | 'list' = 'none'
  let blankSeen = false
  let fence: { marker: string } | null = null
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i].text
    const mark = fenceOf(l)
    if (fence) {
      if (mark && mark.bare && mark.marker[0] === fence.marker[0] && mark.marker.length >= fence.marker.length) fence = null
      continue
    }
    const indent = l.search(/[^ \t]/)
    if (indent < 0) {
      if (inside === 'quote') inside = 'none'
      blankSeen = true
      continue
    }
    if (mark) {
      fence = mark
      if (indent < 2) inside = 'none'
      blankSeen = false
      continue
    }
    // `$$x$$` on one line, or a `$$` line with another one further down.
    if (l[indent] === '$' && indent < 4) {
      const t = l.trim()
      let tex: string | undefined
      if (t === '$$') {
        for (let j = i + 1; j < lines.length && !fenceOf(lines[j].text); j++) {
          if (lines[j].text.trim() !== '$$') continue
          tex = lines.slice(i + 1, j).map((x) => x.text).join('\n')
          i = j
          break
        }
      } else if (t.length > 4 && t.startsWith('$$') && t.endsWith('$$') && !t.slice(2, -2).includes('$$')) tex = t.slice(2, -2)
      if (tex !== undefined) {
        if (indent < 2) inside = 'none'
        blankSeen = false
        continue
      }
    }
    // Which container is this line in? Only `>`, list markers and lazy lines after them matter.
    if (l[indent] === '>' && indent < 4) inside = 'quote'
    else if (LIST_ITEM.test(l)) inside = 'list'
    else if (inside === 'list' && blankSeen) { if (indent < 2) inside = 'none' }
    else if (inside !== 'none' && OTHER_BLOCK.test(l)) inside = 'none'
    blankSeen = false

    // A table: this line and a delimiter row under it with as many cells.
    const d = lines[i + 1]
    if (inside !== 'none' || !d || !isDelimiter(d.text) || OTHER_BLOCK.test(l)) continue
    const marks = cellsOf(d.text)
    const columns = cellsOf(l).length
    if (!columns || columns !== marks.length) continue
    const aligns = marks.map((c): Align => {
      const left = d.text[c.from] === ':', right = d.text[c.to - 1] === ':'
      return left && right ? 'center' : left ? 'left' : right ? 'right' : 'none'
    })
    let end = i + 1
    while (end + 1 < lines.length && /[^ \t]/.test(lines[end + 1].text) && !OTHER_BLOCK.test(lines[end + 1].text)) end++
    out.push({ from: lines[i].from, to: lines[end].from + lines[end].text.length, lines: lines.slice(i, end + 1), aligns })
    i = end
  }
  return out
}

const around = (t: Table, offset: number) => t.from <= offset && offset <= t.to
/** Whether a table starts at `from`. An edit must leave it there: a header cell like ":-:", once it has
 * pipes around it, can read as the delimiter row of the line above. */
const hasTable = (text: string, from: number) => tablesOf(text).some((t) => t.from === from)

/** Where the pipes that split a line are: those without a backslash. */
function pipes(line: string): number[] {
  const out: number[] = []
  for (let i = 0, escaped = false; i < line.length; i++) {
    if (line[i] === '|' && !escaped) out.push(i)
    escaped = line[i] === '\\' && !escaped
  }
  return out
}
const hasLeadingPipe = (line: string) => /^\p{White_Space}*\|/u.test(line)
const hasTrailingPipe = (line: string) => {
  const last = pipes(line).pop()
  return last !== undefined && isBlank(line.slice(last + 1))
}
/** Which cell of a line the position `x` in it is in. -1 before a leading pipe. */
function cellIndex(line: string, x: number, columns: number): number {
  const all = pipes(line)
  const column = all.filter((p) => p < x).length - (hasLeadingPipe(line) ? 1 : 0)
  // Past a trailing pipe is still the last cell, except a space or more past it in a short row:
  // that is the next, missing column.
  if (!hasTrailingPipe(line)) return column
  const count = cellsOf(line).length
  const missing = count < columns && x > (all[all.length - 1] ?? 0) + 1
  return missing ? column : Math.min(column, count - 1)
}

const written = (cells: string[]) => `| ${cells.join(' | ')} |`
const emptyRow = (columns: number) => '|' + '  |'.repeat(columns)
const delimiterCell = (align: Align, width: number) => {
  const left = align === 'left' || align === 'center', right = align === 'right' || align === 'center'
  return (left ? ':' : '') + '-'.repeat(width - +left - +right) + (right ? ':' : '')
}

// East Asian wide and full-width characters (UAX #11). Emoji are found by their Unicode properties.
const WIDE = [
  [0x1100, 0x115f], [0x2329, 0x232a], [0x2e80, 0x303e], [0x3041, 0x33ff], [0x3400, 0x4dbf], [0x4e00, 0x9fff],
  [0xa000, 0xa4cf], [0xa960, 0xa97f], [0xac00, 0xd7a3], [0xf900, 0xfaff], [0xfe10, 0xfe19], [0xfe30, 0xfe6f],
  [0xff00, 0xff60], [0xffe0, 0xffe6], [0x16fe0, 0x16fe4], [0x17000, 0x18cff], [0x1aff0, 0x1b2ff],
  [0x1f200, 0x1f2ff], [0x20000, 0x2fffd], [0x30000, 0x3fffd],
]
const segmenter = new Intl.Segmenter()
const characters = (s: string) => Array.from(segmenter.segment(s), (x) => x.segment)
/** The columns a text takes in a fixed-width font: 2 for a wide character or an emoji, otherwise 1. */
function displayWidth(s: string): number {
  return characters(s).reduce((total, c) => {
    const first = c.codePointAt(0)!
    const wide = /^\p{Emoji_Presentation}/u.test(c) || (/^\p{Emoji}/u.test(c) && c.includes('\uFE0F'))
      || WIDE.some(([a, b]) => first >= a && first <= b)
    return total + (wide ? 2 : 1)
  }, 0)
}

/** Which characters of `a` and `b` stay: a longest common subsequence, or none if that costs too much. */
function matching(a: string[], b: string[]): [number, number][] {
  let p = 0, s = 0
  while (p < a.length && p < b.length && a[p] === b[p]) p++
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++
  const x = a.slice(p, a.length - s), y = b.slice(p, b.length - s)
  const out: [number, number][] = a.slice(0, p).map((_, i) => [i, i])
  // Only added or only removed, as when a table is lined up or gets a column: no search needed.
  const [less, more] = x.length <= y.length ? [x, y] : [y, x]
  let middle: [number, number][] = []
  for (let i = 0, j = 0; i < more.length && j < less.length; i++) {
    if (less[j] === more[i]) middle.push(x.length <= y.length ? [j++, i] : [i, j++])
  }
  if (middle.length < less.length && x.length * y.length <= 250_000) {
    const n = y.length + 1, len = new Int32Array((x.length + 1) * n)
    for (let i = x.length - 1; i >= 0; i--) {
      for (let j = y.length - 1; j >= 0; j--) {
        len[i * n + j] = x[i] === y[j] ? len[(i + 1) * n + j + 1] + 1 : Math.max(len[(i + 1) * n + j], len[i * n + j + 1])
      }
    }
    middle = []
    for (let i = 0, j = 0; i < x.length && j < y.length;) {
      if (x[i] === y[j]) middle.push([i++, j++])
      else if (len[(i + 1) * n + j] >= len[i * n + j + 1]) i++
      else j++
    }
  }
  for (const [i, j] of middle) out.push([p + i, p + j])
  for (let k = s; k > 0; k--) out.push([a.length - k, b.length - k])
  return out
}

/** The characters a delimiter row keeps: pipe with pipe, and in each cell colon with colon, first dash with first
 * and last with last. New dashes then go in between, and the spaces around them are changes of their own, so two
 * devices that line up the same row still leave a delimiter row. A run over the whole row would instead pair one
 * column's dashes with another's. */
function delimiterMatching(a: string, b: string): [number, number][] {
  const out: [number, number][] = []
  const x = cellsOf(a), y = cellsOf(b), p = pipes(a), q = pipes(b)
  // Lining up writes the outer pipes: a new leading one has no partner.
  const lead = hasLeadingPipe(b) ? q.shift()! : -1
  if (hasLeadingPipe(a)) out.push([p.shift()!, lead])
  x.forEach((c, k) => {
    const d = y[k], s = a.slice(c.from, c.to), t = b.slice(d.from, d.to)
    if (s.startsWith(':') && t.startsWith(':')) out.push([c.from, d.from])
    const first = s.indexOf('-'), last = s.lastIndexOf('-'), start = t.indexOf('-'), end = t.lastIndexOf('-')
    if (first < last && start < end) out.push([c.from + first, d.from + start])
    out.push([c.from + last, d.from + end])
    if (s.endsWith(':') && t.endsWith(':')) out.push([c.to - 1, d.to - 1])
    if (k < p.length && k < q.length) out.push([p[k], q[k]])
  })
  return out
}

/** One line's edits, `at` being where it starts. The characters that aren't padding are matched first, so that
 * moving a cell's padding never takes its text out and puts it in again. */
function lineChanges(old: string, next: string, at: number, delimiter: boolean): Change[] {
  if (old === next) return []
  const a = characters(old), b = characters(next)
  let kept: number[][]
  // A delimiter row is ASCII, so its offsets count characters too. With a column added or removed it isn't cell for cell.
  if (delimiter && cellsOf(old).length === cellsOf(next).length) kept = delimiterMatching(old, next)
  else {
    const text = (s: string[]) => s.flatMap((c, i) => (c === ' ' || c === '\t' ? [] : [i]))
    // Here too the first dash of a run is matched only with a first one, and the last with a last one.
    const key = (s: string[], i: number) => (s[i] !== '-' ? s[i] : s[i + 1] !== '-' ? '-.' : s[i - 1] !== '-' ? '-<' : '-')
    const ia = text(a), ib = text(b)
    kept = matching(ia.map((i) => key(a, i)), ib.map((i) => key(b, i))).map(([x, y]) => [ia[x], ib[y]])
  }
  const out: Change[] = []
  let i = 0, j = 0
  for (const [x, y] of [...kept, [a.length, b.length]]) {
    // Between two kept characters, leave what both sides start and end with.
    let head = 0, tail = 0
    while (head < Math.min(x - i, y - j) && a[i + head] === b[j + head]) head++
    while (tail < Math.min(x - i, y - j) - head && a[x - 1 - tail] === b[y - 1 - tail]) tail++
    const gone = a.slice(i + head, x - tail).join(''), insert = b.slice(j + head, y - tail).join('')
    at += a.slice(i, i + head).join('').length
    if (gone || insert) out.push({ from: at, to: at + gone.length, insert })
    at += gone.length + a.slice(x - tail, x + 1).join('').length
    i = x + 1
    j = y + 1
  }
  return out
}

/** The table around an offset, line by line, and where in it the offset is. */
function tableAt(text: string, offset: number) {
  // A table that shares its lines with U+2028, U+2029 or U+0085 is never rewritten: a line ends there
  // here and not in GFM, so that would break a row in two.
  const held = (t: Table) => {
    const from = Math.max(text.lastIndexOf('\n', t.from - 1), text.lastIndexOf('\r', t.from - 1)) + 1
    const after = /[\n\r]/g
    after.lastIndex = t.to
    return /[\u2028\u2029\u0085]/.test(text.slice(t.from ? from : 0, after.exec(text)?.index ?? text.length))
  }
  const table = tablesOf(text).find((t) => around(t, offset) && !held(t))
  if (!table) return null
  const lines = table.lines.map((l) => l.text), starts = table.lines.map((l) => l.from)
  const eol = text.slice(starts[0] + lines[0].length, starts[1])
  const row = starts.filter((s) => s <= offset).length - 1
  // Cells before `offset` in that line; past the last column in an extra cell (see cellIndex).
  const column = cellIndex(lines[row], offset - starts[row], table.aligns.length)
  const end = (i: number) => starts[i] + lines[i].length

  /** One change over the smallest run of whole lines that differ. null when none do. */
  const edit = (next: string[]): Change | null => {
    let p = 0, q = 0
    while (p < Math.min(lines.length, next.length) && lines[p] === next[p]) p++
    while (q < Math.min(lines.length, next.length) - p && lines[lines.length - 1 - q] === next[next.length - 1 - q]) q++
    const stop = lines.length - q, insert = next.slice(p, next.length - q).join(eol)
    if (p === stop) {
      if (p === next.length - q) return null
      return p < lines.length ? { from: starts[p], to: starts[p], insert: insert + eol } : { from: end(p - 1), to: end(p - 1), insert: eol + insert }
    }
    // Lines go, each with the line break before it: what another device writes in one before it knows is then left at
    // the end of the row above. With the one after it, that would be in the next row's first cell.
    if (p === next.length - q) return { from: end(p - 1), to: end(stop - 1), insert: '' }
    return { from: starts[p], to: end(stop - 1), insert }
  }
  const applied = (c: Change | null) => (c ? text.slice(0, c.from) + c.insert + text.slice(c.to) : text)
  /** Only the characters that differ: what is sent to other devices to merge. */
  const changes = (next: string[]): Change[] => {
    if (next.length === lines.length) return lines.flatMap((l, i) => lineChanges(l, next[i], starts[i], i === 1))
    const e = edit(next)
    return e ? [e] : []
  }
  return { table, lines, starts, eol, row, column, edit, applied, changes }
}
type Found = NonNullable<ReturnType<typeof tableAt>>

/** The change that makes the table `next`, with the caret at the end of a cell's text. */
function command(t: Found, next: string[], row: number, cell: number): TableEdit | null {
  const after = t.applied(t.edit(next))
  if (!hasTable(after, t.table.from)) return null
  const line = next[row], cells = cellsOf(line)
  // A short row keeps the caret in its missing column if the space for that is there.
  const missing = cell >= cells.length && cells.length < t.table.aligns.length && hasTrailingPipe(line) && /\p{White_Space}$/u.test(line)
  const x = missing || !cells.length ? line.length : cells[Math.min(cell, cells.length - 1)].to
  const start = linesOf(after).filter((l) => l.from >= t.table.from)[row]?.from ?? after.length
  return { changes: t.changes(next), cursor: start + x }
}

/** Lines up the table that contains `offset` and says where `offset` is then. null when nothing would change,
 * or over 200 rows. */
function lineUp(text: string, offset: number): TableEdit | null {
  const t = tableAt(text, offset)
  if (!t || t.table.lines.length - 2 > 200) return null
  const { aligns } = t.table
  const rows = t.lines.map((l) => cellsOf(l).map((c) => l.slice(c.from, c.to)))
  const widths = aligns.map((_, c) => rows.reduce((w, r, i) => (i !== 1 && c < r.length ? Math.max(w, displayWidth(r[c])) : w), 3))
  const next = rows.map((row, i) => {
    if (i === 1) return written(aligns.map((a, c) => delimiterCell(a, widths[c])))
    const cells = [...row]
    while (cells.length < aligns.length) cells.push('')
    aligns.forEach((align, c) => { // extra cells stay as typed
      const pad = widths[c] - displayWidth(cells[c])
      const left = align === 'right' ? pad : align === 'center' ? Math.floor(pad / 2) : 0
      cells[c] = ' '.repeat(left) + cells[c] + ' '.repeat(pad - left)
    })
    return written(cells)
  })
  const edit = t.edit(next)
  if (!edit) return null
  const after = t.applied(edit)
  if (!hasTable(after, t.table.from)) return null
  const starts = linesOf(after).filter((l) => l.from >= t.table.from).map((l) => l.from)
  /** Where a position of the old text is now: in the same cell, as far into its text. */
  const moved = (p: number) => {
    if (p < edit.from) return p
    if (p > edit.to) return p + after.length - text.length
    const i = t.row, x = p - t.starts[i], old = t.lines[i], line = next[i]
    if (old === line) return starts[i] + Math.min(x, line.length)
    const bars = pipes(old), cells = cellsOf(old), filled = cellsOf(line)
    const c = Math.max(0, cellIndex(old, x, aligns.length))
    // In a missing column: the cell that lining up has just written.
    if (c >= cells.length) return starts[i] + filled[c].from
    if (hasLeadingPipe(old) && x <= bars[0]) return starts[i]
    // The end of the line, but in a short row that would be another column.
    if (hasTrailingPipe(old) && x > bars[bars.length - 1]) return starts[i] + (cells.length < aligns.length ? filled[c].to : line.length)
    return starts[i] + filled[c].from + Math.max(0, Math.min(x - cells[c].from, filled[c].to - filled[c].from))
  }
  return { changes: t.changes(next), cursor: moved(offset) }
}

/** 3×2: three columns, a header and two empty rows, below the caret's line or on it when it is blank. */
function insertTable(text: string, from: number, to: number): TableEdit | null {
  if (tablesOf(text).some((t) => around(t, from))) return null
  const eol = text.includes('\r') ? '\r\n' : '\n'
  const lines = linesOf(text)
  if (!text || /[\n\r\u2028\u2029\u0085]$/.test(text)) lines.push({ from: text.length, text: '' })
  const at = lines.filter((l) => l.from <= to).length - 1
  const line = lines[at], end = line.from + line.text.length
  const blank = isBlank(line.text)
  const range = blank ? { from: line.from, to: end } : { from: end, to: end }
  const before = !blank ? eol + eol : at > 0 && !isBlank(lines[at - 1].text) ? eol : ''
  const after = lines[at + 1] && lines[at + 1].from < text.length && !isBlank(lines[at + 1].text) ? eol : ''
  const insert = before + [emptyRow(3), written(['---', '---', '---']), emptyRow(3), emptyRow(3)].join(eol) + after
  const top = range.from + before.length
  // Inside a code block, say, it wouldn't be a table.
  if (!hasTable(text.slice(0, range.from) + insert + text.slice(range.to), top)) return null
  return { changes: [{ ...range, insert }], cursor: top + 2 }
}

/** The command `action` for a selection from `from` to `to` (UTF-16 offsets). null: not in a table, or the
 * action isn't possible there. No changes only moves the caret. */
export function tableEdit(text: string, from: number, to: number, action: TableAction): TableEdit | null {
  if (action === 'insertTable') return insertTable(text, from, to)
  if (action === 'lineUp') return lineUp(text, from)
  const t = tableAt(text, from)
  if (!t) return null
  const n = t.table.aligns.length
  const lines = [...t.lines]
  // Lines count as in the note: 0 is the header, 1 the delimiter row, the body starts at 2.
  const { row } = t, column = Math.max(0, t.column)
  const texts = (i: number) => cellsOf(lines[i]).map((c) => lines[i].slice(c.from, c.to))
  /** A short row still has every column, and a long one its extra cells. */
  const width = (i: number) => Math.max(n, cellsOf(lines[i]).length)
  const go = (i: number, cell: number) => {
    if (i === lines.length) lines.push(emptyRow(n))
    else if (cell >= cellsOf(lines[i]).length) {
      const missing = n - cellsOf(lines[i]).length
      let line = lines[i].replace(/(?<!\p{White_Space})\p{White_Space}+$/u, '')
      if (!hasTrailingPipe(line)) line += ' |'
      lines[i] = line + '  |'.repeat(missing)
    }
    return command(t, lines, i, cell)
  }
  const newRow = (i: number) => {
    lines.splice(i, 0, emptyRow(n))
    return command(t, lines, i, Math.min(column, n - 1))
  }

  switch (action) {
    case 'nextCell': {
      // The delimiter row counts as the header's last cell.
      const [i, c] = row === 1 ? [0, n - 1] : [row, column]
      if (c + 1 < width(i)) return go(i, c + 1)
      return go(i === 0 ? 2 : i + 1, 0)
    }
    case 'previousCell': {
      if (row === 1) return go(0, n - 1)
      if (column > 0) return go(row, column - 1)
      if (row === 0) return null
      const i = row === 2 ? 0 : row - 1
      return go(i, width(i) - 1)
    }
    case 'newRow': {
      // At the very start of the table ↩ is a plain line break.
      if (from <= t.table.from) return null
      if (row >= 2 && row === lines.length - 1 && texts(row).every((c) => !c)) {
        // ↩ in an empty last row leaves the table: the row goes, one blank line stays before the caret.
        const { from: start, text: line } = t.table.lines[row]
        return { changes: [{ from: start, to: start + line.length, insert: t.eol }], cursor: start + t.eol.length }
      }
      return newRow(Math.max(row + 1, 2))
    }
    case 'rowAbove': return row < 2 ? null : newRow(row)
    case 'rowBelow': return newRow(Math.max(row + 1, 2))
    case 'deleteRow': {
      if (row < 2) return null
      lines.splice(row, 1)
      // The row that takes its place, else the one above, else the header.
      return command(t, lines, row < lines.length ? row : row > 2 ? row - 1 : 0, column)
    }
    case 'columnLeft':
    case 'columnRight': {
      if (t.column >= n) return null
      const added = action === 'columnLeft' ? column : column + 1, target = row === 1 ? 0 : row
      lines.forEach((_, i) => {
        const cells = texts(i)
        // A row too short to reach the new column stays as it is, unless the caret goes there.
        if (cells.length < added && i !== target) return
        while (cells.length < added) cells.push('')
        cells.splice(added, 0, i === 1 ? '---' : '')
        lines[i] = written(cells)
      })
      return command(t, lines, target, added)
    }
    case 'deleteColumn': {
      if (n <= 1 || t.column >= n) return null
      lines.forEach((_, i) => {
        const cells = texts(i)
        if (column >= cells.length) return
        cells.splice(column, 1)
        lines[i] = written(cells)
      })
      return command(t, lines, row === 1 ? 0 : row, Math.min(column, n - 2))
    }
    case 'alignLeft':
    case 'alignCenter':
    case 'alignRight': {
      if (t.column >= n) return null
      const align: Align = action === 'alignLeft' ? 'left' : action === 'alignCenter' ? 'center' : 'right'
      const cell = cellsOf(lines[1])[column], line = lines[1]
      if (t.table.aligns[column] !== align) {
        lines[1] = line.slice(0, cell.from) + delimiterCell(align, Math.max(3, cell.to - cell.from)) + line.slice(cell.to)
      }
      // Only the delimiter row changes, so the caret keeps its place.
      const delta = lines[1].length - line.length
      const a = t.starts[1] + cell.from, b = t.starts[1] + cell.to
      const cursor = from >= b ? from + delta : from > a ? Math.min(from, b + delta) : from
      return { changes: t.changes(lines), cursor }
    }
  }
}

/** Whether a line ends the table above it. A delimiter row can look like a list item: `- | -`. */
const endsTable = (line: string) => /^[ \t]*$/.test(line) || (OTHER_BLOCK.test(line) && !DELIMITER.test(line))

/** Whether the caret's line could be in a table: a key in ordinary text never reads the whole note.
 * `above`: the answer for a line further up, so that a change of many lines reads each of them once. */
function mayBeTable(doc: Text, pos: number, above?: { line: number; table: boolean }): boolean {
  const at = doc.lineAt(pos).number
  const marked = (n: number) => /\||:-|-:/.test(doc.line(n).text)
  for (let n = at; n > 0; n--) {
    if (n === above?.line) return above.table
    if (endsTable(doc.line(n).text)) return false
    // A header may have no pipe of its own, only the delimiter row under it.
    if (marked(n) || (n === at && n < doc.lines && marked(n + 1))) return true
  }
  return false
}

/** Runs a table command at the caret. false when there was nothing to do. */
export function runTable(view: EditorView, action: TableAction): boolean {
  // While an input method composes, nothing moves the caret or rewrites its line.
  if (view.compositionStarted) return false
  const { from, to } = view.state.selection.main
  if (action !== 'insertTable' && !mayBeTable(view.state.doc, from)) return false
  const e = tableEdit(view.state.doc.toString(), from, to, action)
  if (!e) return false
  // A user event of its own: an undo step apart from the typing before it, and it counts as editing.
  view.dispatch({ changes: e.changes, selection: { anchor: e.cursor }, userEvent: 'input.table', scrollIntoView: true })
  return true
}

const counts = (tr: Transaction) => !tr.annotation(Mirrored) && ['input', 'delete', 'move'].some((e) => tr.isUserEvent(e))
const quiet = (tr: Transaction) => !!tr.annotation(Mirrored) || tr.isUserEvent('undo') || tr.isUserEvent('redo')

/** The lines a change touches, down to the first blank one: no table goes on past it. */
function touched(doc: Text, from: number, to: number): string {
  const out: string[] = []
  for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number && !isBlank(doc.line(n).text); n++) out.push(doc.line(n).text)
  return out.join('\n')
}

type Mark = { at: number; depth: number } // a position in an edited table, and the undo depth from before the edit

/** Lines up a table that was edited, once the caret has left it. */
const lineUpOnLeave = ViewPlugin.fromClass(class {
  private marks: Mark[] = [] // the edited tables that aren't lined up yet
  private timer: number | undefined
  constructor(private view: EditorView) {}

  update(u: ViewUpdate) {
    let takenBack = false
    for (const tr of u.transactions) {
      if (tr.docChanged) this.marks = this.marks.map((m) => ({ ...m, at: tr.changes.mapPos(m.at) }))
      // Undone to where it was before the edit: nothing is left to line up.
      if (tr.isUserEvent('undo')) this.marks = this.marks.filter((m) => undoDepth(tr.state) > m.depth)
      if (quiet(tr)) takenBack = true
      else if (counts(tr)) {
        const { doc } = tr.state
        let above: { line: number; table: boolean } | undefined
        tr.changes.iterChangedRanges((fromA, toA, from, to) => {
          // Line breaks or blanks added or removed beside a table leave it as it was.
          if (touched(tr.startState.doc, fromA, toA) === touched(doc, from, to)) return
          // ↩ out of a table leaves a blank line where the change is: the table is just before it. But a heading
          // or list right under a table was no row of it.
          const left = from > 0 && isBlank(doc.lineAt(from).text) && !OTHER_BLOCK.test(tr.startState.doc.lineAt(fromA).text)
          const p = left ? from - 1 : from
          const line = doc.lineAt(p)
          const last = above
          above = { line: line.number, table: mayBeTable(doc, p, above) }
          if (!above.table) return
          // A row right under another changed line is in the same table: the mark there moves down here.
          const joined = last?.table && last.line === line.number - 1 && !OTHER_BLOCK.test(line.text)
          const top = joined ? doc.line(last.line) : line
          const same = (m: Mark) => m.at >= top.from && m.at <= line.to
          const depth = Math.min(undoDepth(tr.startState), ...this.marks.filter(same).map((m) => m.depth))
          this.marks = [...this.marks.filter((m) => !same(m)), { at: p, depth }]
        })
      }
    }
    if (!this.marks.length || !(u.selectionSet || u.docChanged)) return
    const left = this.left()
    if (!left.length) return
    // Undo, redo and changes from elsewhere aren't leaving: forget those tables.
    if (takenBack) this.marks = this.marks.filter((m) => !left.includes(m))
    else this.schedule(0)
  }

  /** The marks whose table the selection is no longer in. Reads the note only when that isn't plain to see. */
  private left(): Mark[] {
    const { doc, selection: { main } } = this.view.state
    const ends = [doc.lineAt(main.anchor).number, doc.lineAt(main.head).number]
    // Lines that all start with a pipe, from the mark's to the caret's, are one table.
    const near = (mark: Mark) => {
      const at = doc.lineAt(mark.at).number
      return ends.some((end) => {
        for (let n = Math.min(at, end); n <= Math.max(at, end); n++) {
          if (at !== end && !/^ {0,3}\|/.test(doc.line(n).text)) return false
        }
        return true
      })
    }
    const far = this.marks.filter((m) => !near(m))
    if (!far.length) return []
    const tables = tablesOf(doc.toString())
    return far.filter((m) => {
      const t = tables.find((t) => around(t, m.at))
      const inside = t && [main.head, main.anchor].find((p) => around(t, p))
      if (inside === undefined) return true
      // Still in it: the mark comes to the caret's line, so the next key press needn't read the note.
      m.at = inside
      return false
    })
  }

  private schedule(delay: number) {
    clearTimeout(this.timer)
    this.timer = window.setTimeout(() => this.lineUp(), delay)
  }

  private lineUp() {
    if (this.view.compositionStarted) return this.schedule(100)
    const left = this.left()
    this.marks = this.marks.filter((m) => !left.includes(m))
    const text = this.view.state.doc.toString()
    const changes = tablesOf(text).filter((t) => left.some((m) => around(t, m.at)))
      .flatMap((t) => lineUp(text, t.from)?.changes ?? [])
    if (!changes.length) return
    // Vim records what changes while it inserts, for `.`: this isn't typing, so it looks away as it does while replaying.
    const macro = Vim.getVimGlobalState_().macroModeState
    const playing = macro.isPlaying
    macro.isPlaying = true
    try {
      this.view.dispatch({ changes, annotations: isolateHistory.of('full') })
    } finally {
      macro.isPlaying = playing
    }
  }

  destroy() { clearTimeout(this.timer) }
})

/** Tab, ⇧Tab, ↩ and ⇧↩ in a table, and lining it up. `insertMode`: false while Vim isn't inserting. */
export function tableEditing(insertMode: () => boolean): Extension {
  // An open completion list has the keys.
  const key = (run: (view: EditorView) => boolean) => (view: EditorView) =>
    insertMode() && completionStatus(view.state) !== 'active' && run(view)
  const inTable = (view: EditorView) => {
    const { head } = view.state.selection.main
    return !view.compositionStarted && mayBeTable(view.state.doc, head) && tablesOf(view.state.doc.toString()).some((t) => around(t, head))
  }
  const newRow = key((v) => runTable(v, 'newRow'))
  return [
    lineUpOnLeave,
    // Before Markdown's own ↩, which is high too: this goes first in the list of extensions.
    Prec.high(keymap.of([
      { key: 'Tab', run: key((v) => runTable(v, 'nextCell')) },
      // In the first cell there is nowhere to go, and ⇧Tab must not leave the editor.
      { key: 'Shift-Tab', run: key((v) => runTable(v, 'previousCell') || inTable(v)) },
      // ⇧↩ too: a line break would split the row.
      { key: 'Enter', run: newRow, shift: newRow },
      { key: 'Alt-Enter', run: key((v) => inTable(v) && insertNewline(v)) },
    ])),
  ]
}
