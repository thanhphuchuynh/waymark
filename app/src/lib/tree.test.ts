import { expect, test } from 'vitest'
import type { NoteMeta, NoteSummary, Notebook } from '../api'
import { groupByNotebook, outline, splitPersonal } from './tree'

const note = (id: string, notebookId: string | null, updatedAt: number, pinned = false): NoteSummary => ({
  snippet: '',
  meta: { id, title: id, notebookId, tags: [], status: null, pinned, trashed: false, createdAt: 0, updatedAt } as NoteMeta,
})

test('groups notes under their notebook, pinned then newest first', () => {
  const g = groupByNotebook([note('a', 'b1', 1), note('b', 'b1', 5), note('c', 'b1', 2, true), note('d', null, 3)])
  expect(g.get('b1')!.map((n) => n.meta.id)).toEqual(['c', 'b', 'a'])
  expect(g.get(null)!.map((n) => n.meta.id)).toEqual(['d'])
})

test('notes whose notebook no longer exists fall back to unfiled', () => {
  const books: Notebook[] = [{ id: 'b1', name: 'Work', children: [] }]
  const g = groupByNotebook([note('x', 'gone', 1)], books)
  expect(g.get(null)!.map((n) => n.meta.id)).toEqual(['x'])
})

test('outline lists headings but ignores code fences', () => {
  expect(outline('# A\ntext\n## B\n```\n# not a heading\n```\n### C')).toEqual([
    { level: 1, text: 'A', line: 1 },
    { level: 2, text: 'B', line: 3 },
    { level: 3, text: 'C', line: 7 },
  ])
})

test('splitPersonal keeps children with their top level', () => {
  const child: Notebook = { id: 'c', name: 'Child', children: [] }
  const books: Notebook[] = [{ id: 'w', name: 'Work', children: [] }, { id: 'p', name: 'Diary', personal: true, children: [child] }]
  const s = splitPersonal(books)
  expect(s.work.map((b) => b.id)).toEqual(['w'])
  expect(s.personal).toEqual([books[1]])
  expect(s.personal[0].children).toEqual([child])
})
