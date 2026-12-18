import { EditorSelection, type EditorState, type TransactionSpec } from '@codemirror/state'

export type FormatKind = 'h1' | 'h2' | 'h3' | 'bold' | 'italic' | 'strike' | 'bullet' | 'numbered' | 'task' | 'link' | 'code'

const WRAP: Partial<Record<FormatKind, [string, string]>> = {
  bold: ['**', '**'], italic: ['*', '*'], strike: ['~~', '~~'], link: ['[[', ']]'], code: ['```\n', '\n```'],
}
const PREFIX: Partial<Record<FormatKind, string>> = {
  h1: '# ', h2: '## ', h3: '### ', bullet: '- ', numbered: '1. ', task: '- [ ] ',
}
// Existing block markers a new line prefix replaces.
const OLD_PREFIX = /^(#{1,6}\s+|[-*]\s+\[[ xX]\]\s+|[-*]\s+|\d+\.\s+)/

/** The edit a formatting-toolbar button makes to the current selection. */
export function formatChange(state: EditorState, kind: FormatKind): TransactionSpec {
  const wrap = WRAP[kind]
  if (wrap) {
    return state.changeByRange((r) => ({
      changes: [{ from: r.from, insert: wrap[0] }, { from: r.to, insert: wrap[1] }],
      range: EditorSelection.range(r.from + wrap[0].length, r.to + wrap[0].length),
    }))
  }
  const prefix = PREFIX[kind]!
  const changes = []
  const seen = new Set<number>()
  for (const r of state.selection.ranges) {
    for (let n = state.doc.lineAt(r.from).number; n <= state.doc.lineAt(r.to).number; n++) {
      if (seen.has(n)) continue
      seen.add(n)
      const line = state.doc.line(n)
      const old = OLD_PREFIX.exec(line.text)?.[0] ?? ''
      changes.push({ from: line.from, to: line.from + old.length, insert: prefix })
    }
  }
  return { changes }
}
