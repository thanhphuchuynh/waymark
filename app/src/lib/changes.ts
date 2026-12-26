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

const LINK = /\[\[[^\]\n]+\]\]/g
/** What makes `body` of `old`, for an editor: one change, or one for each `[[link]]` when only links differ, as after
 * Update Links. A cursor between two of them, or an edited table, keeps its place then. */
export function changesBetween(old: string, body: string): TextChange[] {
  if (old === body) return []
  const words = old.split(LINK), links = old.match(LINK) ?? [], now = body.match(LINK) ?? []
  if (links.length && JSON.stringify(words) === JSON.stringify(body.split(LINK))) {
    let at = 0
    return links.flatMap((link, i) => {
      const from = at + words[i].length + 2
      at = from + link.length - 2
      return link === now[i] ? [] : [{ from, to: at - 2, insert: now[i].slice(2, -2) }]
    })
  }
  let a = 0
  while (a < old.length && a < body.length && old[a] === body[a]) a++
  let b = 0
  while (b < old.length - a && b < body.length - a && old[old.length - 1 - b] === body[body.length - 1 - b]) b++
  return [{ from: a, to: old.length - b, insert: body.slice(a, body.length - b) }]
}

export const applyChanges = (body: string, changes: TextChange[]) =>
  changes.reduceRight((t, c) => t.slice(0, c.from) + c.insert + t.slice(c.to), body)
