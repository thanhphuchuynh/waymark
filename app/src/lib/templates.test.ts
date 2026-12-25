// @vitest-environment jsdom
import { EditorView } from '@codemirror/view'
import { expect, test } from 'vitest'
import type { NoteSummary } from '../api'
import { placeholderChips, splitTemplates } from './templates'

const note = (id: string, title: string, template = false): NoteSummary =>
  ({ meta: { id, title, notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 0, template }, snippet: '' })

test('templates are split off and ordered by title, ignoring case, then by id', () => {
  const all = [note('a', 'meeting', true), note('b', 'A note'), note('c', 'Bug report', true), note('e', '', true), note('d', '', true), note('f', 'Zoo', true)]
  const { notes, templates } = splitTemplates(all)
  expect(notes.map((n) => n.meta.id)).toEqual(['b'])
  // An untitled one sorts as "Untitled".
  expect(templates.map((n) => n.meta.id)).toEqual(['c', 'a', 'd', 'e', 'f'])
})

test('only the four exact names are chips, also after typing', () => {
  const view = new EditorView({ doc: '# {{title}}\n{{date}} {{time}} {{date:X}} {{ title }} {{Date}}', extensions: [placeholderChips], parent: document.body })
  const chips = () => [...view.dom.querySelectorAll('.cm-placeholder')].map((el) => el.textContent)
  expect(chips()).toEqual(['{{title}}', '{{date}}', '{{time}}'])
  view.dispatch({ changes: { from: view.state.doc.length, insert: '\n{{cursor}}' } })
  expect(chips()).toEqual(['{{title}}', '{{date}}', '{{time}}', '{{cursor}}'])
  view.destroy()
})
