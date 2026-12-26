// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { NoteSummary } from '../api'
import { splitTemplates } from '../lib/templates'
import { groupByNotebook } from '../lib/tree'
import Sidebar from './Sidebar'

beforeEach(() => { localStorage.clear(); mockIPC(() => null) })
afterEach(() => { cleanup(); clearMocks() })

const note = (id: string, title: string, template = false): NoteSummary =>
  ({ meta: { id, title, notebookId: 'b', tags: ['bug'], status: 'active', pinned: false, trashed: false, createdAt: 0, updatedAt: 0, template }, snippet: '' })

const side = (all: NoteSummary[], over: { mode?: 'notes' | 'status' | 'tags' } = {}) => {
  const { notes, templates } = splitTemplates(all)
  const on = { onNewNote: vi.fn(), onNewFrom: vi.fn(), onNewTemplate: vi.fn(), onToday: vi.fn() }
  localStorage.setItem('waymark.expanded', JSON.stringify(['b', 'status:active', 'tag:bug']))
  render(() => <Sidebar mode={over.mode ?? 'notes'} notebooks={[{ id: 'b', name: 'Work', children: [] }]} byBook={groupByNotebook(notes)} notes={notes} trash={[]}
    tags={[{ name: 'bug', color: '#fff' }]} templates={templates} {...on}
    onOpen={() => {}} onSearch={() => {}} onChanged={() => {}} onTrash={() => {}} onRestore={() => {}}
    onEmptyTrash={() => {}} onNoteDropped={() => {}} onMeta={() => {}} onRemind={() => {}} onError={() => {}} />)
  return on
}
const group = () => screen.getByRole('button', { name: /^Templates/ })
const menu = () => screen.getByLabelText('New note, or from a template') as HTMLSelectElement
const options = (s: HTMLSelectElement) => [...s.options].slice(1).map((o) => o.textContent)

test('a template shows only under Templates, and not in any count', () => {
  side([note('n1', 'Plain'), note('t1', 'Bug report', true)])
  expect(screen.getByText('Plain')).toBeTruthy()
  expect(screen.queryByText('Bug report', { selector: 'button.row span' })).toBeNull()
  expect(screen.getByRole('button', { name: /Work/, expanded: true }).textContent).toContain('1')
  expect(group().textContent).toBe('▸Templates1')
  fireEvent.click(group())
  expect(screen.getByText('Bug report', { selector: 'button.row span' })).toBeTruthy()
  // Settings has it.
  expect(screen.queryByLabelText('Daily note template')).toBeNull()
})

test.each(['status', 'tags'] as const)('the %s groups leave templates out', (mode) => {
  side([note('n1', 'Plain'), note('t1', 'Bug report', true)], { mode })
  expect(screen.getByText('Plain')).toBeTruthy()
  expect(screen.queryByText('Bug report')).toBeNull()
})

test('the empty Templates group says how to make one, and + makes a new one', () => {
  const on = side([])
  fireEvent.click(group())
  expect(screen.getByText('No templates')).toBeTruthy()
  expect(screen.getByText('Make any note a template with Make Template in its Info panel')).toBeTruthy()
  fireEvent.click(screen.getByLabelText('New Template'))
  expect(on.onNewTemplate).toHaveBeenCalled()
})

test('the menu beside New note makes notes and resets itself', () => {
  const on = side([note('t2', 'Meeting', true), note('t1', 'Bug report', true)])
  expect(options(menu())).toEqual(['Blank Note', 'Bug report', 'Meeting', "Today's Note", 'Manage Templates…'])
  expect(menu().querySelector('optgroup')!.label).toBe('From template')
  const pick = (value: string) => { fireEvent.change(menu(), { target: { value } }); expect(menu().value).toBe('') }
  pick('blank')
  expect(on.onNewNote).toHaveBeenCalledWith(null)
  pick('from:t1')
  expect(on.onNewFrom).toHaveBeenCalledWith('t1')
  pick('today')
  expect(on.onToday).toHaveBeenCalled()
  expect(group().getAttribute('aria-expanded')).toBe('false')
  pick('manage')
  expect(group().getAttribute('aria-expanded')).toBe('true')
  expect(document.activeElement).toBe(group())
})

test('with no templates the menu has no template entries', () => {
  side([])
  expect(options(menu())).toEqual(['Blank Note', "Today's Note", 'Manage Templates…'])
  expect(menu().querySelector('optgroup')).toBeNull()
})

// In Chromium on Windows an arrow or a letter on a closed select picks at once, without opening it.
test('keys that would pick on the closed menu open it instead', () => {
  side([note('t1', 'Bug report', true)])
  const open = vi.fn()
  menu().showPicker = open
  for (const key of ['ArrowDown', 'ArrowUp', 'ArrowRight', 'Home', 'End', 'PageDown', 't']) expect(fireEvent.keyDown(menu(), { key }), key).toBe(false)
  expect(open).toHaveBeenCalledTimes(7)
  for (const over of [{ key: ' ' }, { key: 'Enter' }, { key: 'Tab' }, { key: 'F4' }, { key: 'ArrowDown', altKey: true }, { key: 'n', ctrlKey: true }, { key: 'k', metaKey: true }])
    expect(fireEvent.keyDown(menu(), over), over.key).toBe(true)
  expect(menu().options[0].textContent).toBe('Choose…')
})

test('the delete confirmation counts the notes and templates inside', () => {
  side([note('n1', 'Plain'), note('t1', 'Bug report', true)])
  fireEvent.click(screen.getByLabelText('Delete notebook Work'))
  expect(screen.getByRole('alertdialog').textContent).toContain('Its 2 notes move to Trash, including those in notebooks inside it.')
})

test('a notebook with only a template says so too', () => {
  side([note('t1', 'Bug report', true)])
  fireEvent.click(screen.getByLabelText('Delete notebook Work'))
  expect(screen.getByRole('alertdialog').textContent).toContain('Its 1 note moves to Trash.')
})
