import type { ChangeSet } from '@codemirror/state'
import type { TextChange } from '../api'

/** CodeMirror positions are UTF-16 offsets already; `fromA/toA` are in the pre-batch document. */
export function toTextChanges(changes: ChangeSet): TextChange[] {
  const out: TextChange[] = []
  changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    out.push({ from: fromA, to: toA, insert: inserted.toString() })
  })
  return out
}
