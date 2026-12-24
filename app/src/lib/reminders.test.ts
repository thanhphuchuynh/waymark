import { expect, test } from 'vitest'
import type { DueBucket, NoteSummary, Reminder, ReminderView, Status } from '../api'
import { byDue, chipTone, dueGroupTitle, dueSections, dueTone, quickChoices, reminderGroups, reminderLabel, remindChoice, repeatLabel, toggleStartsOn } from './reminders'

/** A device-local time, so the cases hold in any zone. */
const at = (s: string) => new Date(s.replace(' ', 'T'))

test('quickChoicesAt', () => {
  const dates = (s: string) => quickChoices(at(s)).map((c) => c.date)
  // 2026-12-22 is a Tuesday.
  expect(quickChoices(at('2026-12-22 10:00')).map((c) => c.label)).toEqual(['Later today', 'Tomorrow', 'This weekend', 'Next week'])
  expect(dates('2026-12-22 10:00')).toEqual(['2026-12-22 18:00', '2026-12-23 09:00', '2026-12-26 09:00', '2026-12-28 09:00'].map(at))
  expect(dates('2026-12-22 16:00')).toEqual(['2026-12-22 19:00', '2026-12-23 09:00', '2026-12-26 09:00', '2026-12-28 09:00'].map(at))
  expect(dates('2026-12-26 08:00')).toEqual(['2026-12-26 18:00', '2026-12-27 09:00', '2026-12-26 09:00', '2026-12-28 09:00'].map(at))
  expect(dates('2026-12-27 20:00')).toEqual(['2026-12-27 23:00', '2026-12-28 09:00', '2027-01-02 09:00', '2026-12-28 09:00'].map(at))
})

test('chipLabelAndTone', () => {
  // 26 Dec 2025 is a Friday.
  const r: Reminder = { gen: 'g', at: '2025-12-26T18:00', zone: 'Europe/Berlin', repeat: 'weekly', message: null, fromDue: false }
  const v: ReminderView = { dueAt: null, dueKey: null, nextAt: Date.parse('2025-12-26T17:00Z'), nextKey: 'g/2025-12-26T18:00', missed: 0, bucket: 'today' }
  const now = new Date('2025-12-26T09:00Z')
  const gb = (view: ReminderView | null, zone = 'Europe/Berlin') => reminderLabel(r, view, now, 'en-GB', zone)
  expect(gb(v)).toBe('Fri 26 Dec, 18:00 · every week')
  expect(gb(v, 'America/New_York')).toBe('Fri 26 Dec, 12:00 · every week')
  expect(gb({ ...v, missed: 3 })).toBe('Fri 26 Dec, 18:00 · every week · missed 3 times')
  expect(gb(null, 'America/New_York')).toBe('Fri 26 Dec, 12:00 · every week') // the first occurrence, from its own zone
  expect([v, { ...v, bucket: 'overdue' as const }, { ...v, bucket: 'upcoming' as const }].map(chipTone)).toEqual(['today', 'overdue', 'plain'])
  expect((['none', 'daily', 'weekdays', 'weekly', 'monthly', 'yearly'] as const).map(repeatLabel))
    .toEqual([null, 'every day', 'every weekday', 'every week', 'every month', 'every year'])
})

const note = (id: string, due: string | null, dueBucket: DueBucket | null, updatedAt: number, status: Status = 'active'): NoteSummary => ({
  meta: { id, title: id, notebookId: null, tags: [], status, pinned: false, trashed: false, createdAt: 0, updatedAt, due, reminder: null },
  snippet: '', reminder: null, dueBucket,
})

test('dueSectionsAndSort', () => {
  const notes = [note('none', null, null, 9), note('later', '2027-03-01', 'later', 1), note('over', '2026-12-01', 'overdue', 1),
    note('today', '2026-12-24', 'today', 1), note('week2', '2026-12-27', 'week', 5), note('week1', '2026-12-27', 'week', 7)]
  const s = [...notes].sort(byDue)
  expect(s.map((n) => n.meta.id)).toEqual(['over', 'today', 'week1', 'week2', 'later', 'none'])
  const sections = dueSections(s)
  expect(sections.map(([b]) => b)).toEqual(['overdue', 'today', 'week', 'later', null])
  expect(sections.map(([b]) => dueGroupTitle(b))).toEqual(['Overdue', 'Today', 'This week', 'Later', 'No due date'])
  expect(sections[2][1].map((n) => n.meta.id)).toEqual(['week1', 'week2'])
  expect([notes[2], notes[3], notes[1]].map(dueTone)).toEqual(['overdue', 'today', 'plain'])
  expect(dueTone(note('x', '2026-12-01', 'overdue', 0, 'completed'))).toBe('plain')
  expect(dueTone(note('x', '2026-12-01', 'overdue', 0, 'dropped'))).toBe('plain')
  // Pinned notes stay on top, as in the other sort and on the Mac.
  const pin = note('pin', null, null, 0)
  pin.meta.pinned = true
  expect([...notes, pin].sort(byDue).map((n) => n.meta.id).slice(0, 2)).toEqual(['pin', 'over'])
})

test('reminder groups: overdue oldest first, the others soonest first', () => {
  const r = (id: string, bucket: ReminderView['bucket'], dueAt: number | null, nextAt: number | null): NoteSummary =>
    ({ ...note(id, null, null, 0), reminder: { dueAt, dueKey: null, nextAt, nextKey: null, missed: 0, bucket } })
  const groups = reminderGroups([r('u2', 'upcoming', null, 9), r('o2', 'overdue', 2, 3), r('t', 'today', null, 4), r('o1', 'overdue', 1, 8), r('u1', 'upcoming', null, 7), note('plain', null, null, 0)])
  expect(groups.map(([b, n]) => [b, n.map((x) => x.meta.id)])).toEqual([['overdue', ['o1', 'o2']], ['today', ['t']], ['upcoming', ['u1', 'u2']]])
})

test('the due toggle starts from the saved choice and stays out of the way untouched', () => {
  const made = { fromDue: true } as Reminder, hand = { fromDue: false } as Reminder
  expect([toggleStartsOn('2027-01-01', made), toggleStartsOn('2027-01-01', null), toggleStartsOn('2027-01-01', hand)]).toEqual([true, false, false])
  expect([toggleStartsOn(null, null), toggleStartsOn(null, hand)]).toEqual([true, false])
  expect(remindChoice(true, '2027-01-01', made)).toBeNull()
  expect(remindChoice(false, '2027-01-01', made)).toBe(false)
  expect(remindChoice(true, '2027-01-01', null)).toBe(true)
  expect(remindChoice(true, null, null)).toBe(true)
  expect(remindChoice(false, null, hand)).toBe(false)
})
