// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { NoteMeta, NoteSummary, Reminder } from '../api'
import InfoPanel from './InfoPanel'
import ReminderPanel from './ReminderPanel'
import Sidebar from './Sidebar'

let calls: [string, any][]
beforeEach(() => {
  calls = []
  localStorage.clear()
  mockIPC((cmd, a) => { calls.push([cmd, a]); return meta() })
})
afterEach(() => { cleanup(); clearMocks(); vi.useRealTimers() })

const reminder: Reminder = { gen: 'g', at: '2030-01-04T18:00', zone: 'Europe/Berlin', repeat: 'weekly', message: 'Retry part 4', fromDue: false }
const meta = (over: Partial<NoteMeta> = {}): NoteMeta =>
  ({ id: 'n1', title: 'ETS', notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 0, due: null, reminder: null, ...over })
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone

test('Tomorrow then Set Reminder sends 09:00 and the zone', async () => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date(2026, 11, 22, 10, 0))
  const onClose = vi.fn()
  render(() => <ReminderPanel note={meta()} onClose={onClose} />)
  expect(screen.queryByText('Remove Reminder')).toBeNull()
  fireEvent.click(screen.getByText('Tomorrow'))
  fireEvent.click(screen.getByText('Set Reminder'))
  await waitFor(() => expect(onClose).toHaveBeenCalledWith(meta()))
  expect(calls).toEqual([['set_reminder', { id: 'n1', at: '2026-12-23T09:00', zone, repeat: 'none', message: null }]])
})

test('Remove Reminder clears it', async () => {
  const onClose = vi.fn()
  render(() => <ReminderPanel note={meta({ reminder })} onClose={onClose} />)
  expect((screen.getByLabelText('Message') as HTMLInputElement).maxLength).toBe(200)
  fireEvent.click(screen.getByText('Remove Reminder'))
  await waitFor(() => expect(onClose).toHaveBeenCalled())
  expect(calls).toEqual([['clear_reminder', { id: 'n1' }]])
})

const info = (m: NoteMeta) => render(() => <InfoPanel meta={m} body="" books={[]} onSaved={() => {}} onError={() => {}} onRemind={() => {}} />)

test('moving a due date with the toggle untouched leaves the choice to the vault', () => {
  info(meta({ due: '2030-01-04' }))
  fireEvent.input(screen.getByLabelText('Due date'), { target: { value: '2030-01-05' } })
  fireEvent.click(screen.getByText('Set Due Date'))
  expect(calls).toEqual([['set_due', { id: 'n1', due: '2030-01-05', remind: null }]])
})

test('a first due date reminds unless switched off', () => {
  info(meta())
  expect((screen.getByLabelText('Remind me at 09:00 that day') as HTMLInputElement).checked).toBe(true)
  fireEvent.input(screen.getByLabelText('Due date'), { target: { value: '2030-01-05' } })
  fireEvent.click(screen.getByText('Set Due Date'))
  expect(calls).toEqual([['set_due', { id: 'n1', due: '2030-01-05', remind: true }]])
})

test('a note in the Trash shows its due date and reminder read-only', () => {
  info(meta({ trashed: true, due: '2030-01-04', reminder }))
  expect(screen.getByText(/Retry|every week/)).toBeTruthy()
  expect(screen.queryByLabelText('Due date')).toBeNull()
  expect(screen.queryByText('Remind Me…')).toBeNull()
  expect(screen.queryByLabelText('Remove reminder')).toBeNull()
})

test('the Reminders list groups notes, and rows offer Done, Snooze, Edit and Remove', async () => {
  const upcoming: NoteSummary = { meta: meta({ reminder }), snippet: '', dueBucket: null,
    reminder: { dueAt: null, dueKey: null, nextAt: Date.parse('2030-01-04T17:00Z'), nextKey: 'g/2030-01-04T18:00', missed: 0, bucket: 'upcoming' } }
  const edit = vi.fn()
  render(() => <Sidebar mode="reminders" notebooks={[]} byBook={new Map()} notes={[upcoming]} trash={[]} tags={[]} templates={[]} dailyTemplate={null} onDailyTemplate={() => {}} onNewFrom={() => {}} onNewTemplate={() => {}} onToday={() => {}}
    onOpen={() => {}} onNewNote={() => {}} onSearch={() => {}} onChanged={() => {}} onTrash={() => {}} onRestore={() => {}}
    onEmptyTrash={() => {}} onNoteDropped={() => {}} onMeta={() => {}} onRemind={edit} onError={() => {}} />)
  expect(screen.getByText('Upcoming')).toBeTruthy()
  expect(screen.getByText('Unfiled')).toBeTruthy()
  fireEvent.click(screen.getByLabelText('Edit reminder for ETS'))
  expect(edit).toHaveBeenCalledWith(upcoming.meta)
  // As on the menu beside New note: an arrow on the closed list must not snooze.
  expect(fireEvent.keyDown(screen.getByLabelText('Snooze ETS'), { key: 'ArrowDown' })).toBe(false)
  fireEvent.click(screen.getByLabelText('Done: ETS'))
  const before = Date.now()
  fireEvent.change(screen.getByLabelText('Snooze ETS'), { target: { value: '10' } })
  fireEvent.click(screen.getByLabelText('Remove reminder for ETS'))
  expect(calls.map((c) => c[0])).toEqual(['mark_reminder_done', 'snooze_reminder', 'clear_reminder'])
  expect(calls[0][1]).toEqual({ id: 'n1', key: 'g/2030-01-04T18:00' })
  expect(calls[1][1].until).toBeGreaterThanOrEqual(before + 600_000)
})

test('a Done, Snooze or Remove that fails is reported, and the list still refreshes', async () => {
  mockIPC(() => { throw 'disk full' })
  const overdue: NoteSummary = { meta: meta({ reminder }), snippet: '', dueBucket: null,
    reminder: { dueAt: 0, dueKey: 'k', nextAt: null, nextKey: null, missed: 0, bucket: 'overdue' } }
  const onError = vi.fn(), onChanged = vi.fn(), onMeta = vi.fn()
  render(() => <Sidebar mode="reminders" notebooks={[]} byBook={new Map()} notes={[overdue]} trash={[]} tags={[]} templates={[]} dailyTemplate={null} onDailyTemplate={() => {}} onNewFrom={() => {}} onNewTemplate={() => {}} onToday={() => {}}
    onOpen={() => {}} onNewNote={() => {}} onSearch={() => {}} onChanged={onChanged} onTrash={() => {}} onRestore={() => {}}
    onEmptyTrash={() => {}} onNoteDropped={() => {}} onMeta={onMeta} onRemind={() => {}} onError={onError} />)
  fireEvent.click(screen.getByLabelText('Done: ETS'))
  fireEvent.change(screen.getByLabelText('Snooze ETS'), { target: { value: '60' } })
  fireEvent.click(screen.getByLabelText('Remove reminder for ETS'))
  await waitFor(() => expect(onError.mock.calls).toEqual([['disk full'], ['disk full'], ['disk full']]))
  expect(onChanged).toHaveBeenCalledTimes(3)
  expect(onMeta).not.toHaveBeenCalled()
})
