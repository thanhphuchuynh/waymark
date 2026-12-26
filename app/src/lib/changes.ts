import type { ChangeSet } from '@codemirror/state'
import type { TextChange } from '../api'

/** CodeMirror positions are UTF-16 offsets already; `fromA/toA` are in the pre-batch document. But a Windows line
 * end is one character there and two in `body`, the text the changes go to: each one above moves them by one. */
export function toTextChanges(changes: ChangeSet, body = ''): TextChange[] {
  const out: TextChange[] = [], ends = Array.from(body.matchAll(/\r\n/g), (m, i) => m.index - i)
  let above = 0
  const at = (x: number) => {
    while (above < ends.length && ends[above] < x) above++
    return x + above
  }
  changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    out.push({ from: at(fromA), to: at(toA), insert: inserted.toString() })
  })
  return out
}

export const applyChanges = (body: string, changes: TextChange[]) =>
  changes.reduceRight((t, c) => t.slice(0, c.from) + c.insert + t.slice(c.to), body)
