import type { NoteSummary, Notebook } from '../api'

const allIds = (books: Notebook[], out = new Set<string>()) => {
  for (const b of books) { out.add(b.id); allIds(b.children, out) }
  return out
}

/** Notes keyed by notebook id (null = unfiled), pinned first then newest. */
export function groupByNotebook(notes: NoteSummary[], books?: Notebook[]): Map<string | null, NoteSummary[]> {
  const known = books ? allIds(books) : null
  const g = new Map<string | null, NoteSummary[]>()
  for (const n of notes) {
    let key = n.meta.notebookId
    if (key && known && !known.has(key)) key = null
    if (!g.has(key)) g.set(key, [])
    g.get(key)!.push(n)
  }
  for (const list of g.values()) {
    list.sort((a, b) => Number(b.meta.pinned) - Number(a.meta.pinned) || b.meta.updatedAt - a.meta.updatedAt)
  }
  return g
}

/** Top-level notebooks by section; their children go with them. */
export function splitPersonal(books: Notebook[]) {
  return { personal: books.filter((b) => b.personal), work: books.filter((b) => !b.personal) }
}

export interface Heading { level: number; text: string; line: number }

/** ATX headings outside fenced code blocks; `line` is 1-based. */
export function outline(src: string): Heading[] {
  const out: Heading[] = []
  let fenced = false
  src.split('\n').forEach((l, i) => {
    if (/^\s*(```|~~~)/.test(l)) { fenced = !fenced; return }
    const m = !fenced && /^(#{1,6})\s+(.+?)\s*#*\s*$/.exec(l)
    if (m) out.push({ level: m[1].length, text: m[2], line: i + 1 })
  })
  return out
}
