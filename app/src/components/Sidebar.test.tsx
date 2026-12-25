// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, within } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { NoteSummary } from '../api'
import { splitTemplates } from '../lib/templates'
import { groupByNotebook } from '../lib/tree'
import Sidebar from './Sidebar'

beforeEach(() => { localStorage.clear(); mockIPC(() => null) })
afterEach(() => { cleanup(); clearMocks() })

const note = (id: string, title: string, template = false): NoteSummary =>
  ({ meta: { id, title, notebookId: 'b', tags: ['bug'], status: 'active', pinned: false, trashed: false, createdAt: 0, updatedAt: 0, template }, snippet: '' })

const side = (all: NoteSummary[], over: { mode?: 'notes' | 'status' | 'tags'; dailyTemplate?: string | null } = {}) => {
  const { notes, templates } = splitTemplates(all)
  const on = { onNewNote: vi.fn(), onNewFrom: vi.fn(), onNewTemplate: vi.fn(), onToday: vi.fn(), onDailyTemplate: vi.fn() }
  localStorage.setItem('waymark.expanded', JSON.stringify(['b', 'status:active', 'tag:bug']))
  render(() => <Sidebar mode={over.mode ?? 'notes'} notebooks={[{ id: 'b', name: 'Work', children: [] }]} byBook={groupByNotebook(notes)} notes={notes} trash={[]}
    tags={[{ name: 'bug', color: '#fff' }]} templates={templates} dailyTemplate={over.dailyTemplate ?? null} {...on}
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
})

test.each(['status', 'tags'] as const)('the %s groups leave templates out', (mode) => {
  side([note('n1', 'Plain'), note('t1', 'Bug report', true)], { mode })
  expect(screen.getByText('Plain')).toBeTruthy()
  expect(screen.queryByText('Bug report')).toBeNull()
})

test('the empty Templates group says how to make one, and + makes a new one', () => {
  const on = side([])
  fireEvent.click(group())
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
})

test('with no templates the menu has no template entries', () => {
  side([])
  expect(options(menu())).toEqual(['Blank Note', "Today's Note", 'Manage Templates…'])
  expect(menu().querySelector('optgroup')).toBeNull()
})

test('the daily picker sets Blank or a template', () => {
  const on = side([note('t1', 'Daily log', true)])
  fireEvent.click(group())
  const picker = screen.getByLabelText('Daily note template') as HTMLSelectElement
  expect([...picker.options].map((o) => o.textContent)).toEqual(['Blank', 'Daily log'])
  expect(picker.value).toBe('')
  fireEvent.change(picker, { target: { value: 't1' } })
  expect(on.onDailyTemplate).toHaveBeenCalledWith('t1')
  fireEvent.change(picker, { target: { value: '' } })
  expect(on.onDailyTemplate).toHaveBeenLastCalledWith(null)
})

test('a daily template that is no longer one is shown as missing', () => {
  const on = side([note('t1', 'Daily log', true)], { dailyTemplate: 'gone' })
  fireEvent.click(group())
  const picker = screen.getByLabelText('Daily note template') as HTMLSelectElement
  expect(within(picker).getByRole<HTMLOptionElement>('option', { name: 'Blank (template missing)' }).selected).toBe(true)
  fireEvent.change(picker, { target: { value: '' } })
  expect(on.onDailyTemplate).toHaveBeenCalledWith(null)
})
