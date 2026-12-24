// Labels, quick choices, groups and sorting for reminders and due dates (as in WaymarkKit).
import type { DueBucket, NoteSummary, Reminder, ReminderBucket, ReminderView, Repeat } from '../api'

export type Tone = 'plain' | 'today' | 'overdue'

export const deviceZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone

/** `date` as device-local wall-clock time, the form the core stores: `2026-12-26T18:00`. */
export function localTime(date: Date) {
  const p = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${p(date.getMonth() + 1)}-${p(date.getDate())}T${p(date.getHours())}:${p(date.getMinutes())}`
}

/** The instant of the wall-clock time `at` in `zone`. */
export function instantOf(at: string, zone: string): number {
  const wall = Date.parse(`${at}Z`)
  const fields = new Intl.DateTimeFormat('en-US', { timeZone: zone, hourCycle: 'h23', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' })
  const offset = (t: number) => {
    const f = Object.fromEntries(fields.formatToParts(t).map((x) => [x.type, x.value]))
    return Date.parse(`${f.year}-${f.month}-${f.day}T${f.hour}:${f.minute}Z`) - t
  }
  // The second pass settles times next to a daylight-saving change.
  return wall - offset(wall - offset(wall))
}

/** The reminder panel's shortcuts. */
export function quickChoices(now: Date): { label: string; date: Date }[] {
  const on = (days: number, hour: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + days, hour)
  // Days until the first `weekday` 09:00 that is at least `from` days ahead.
  const nine = (weekday: number, from: number) => {
    let days = from
    while (on(days, 9).getDay() !== weekday || on(days, 9) <= now) days++
    return on(days, 9)
  }
  return [
    { label: 'Later today', date: now > on(0, 15) ? new Date(now.getTime() + 3 * 3_600_000) : on(0, 18) },
    { label: 'Tomorrow', date: on(1, 9) },
    { label: 'This weekend', date: nine(6, 0) },
    // The first Monday after today, so never later today.
    { label: 'Next week', date: nine(1, 1) },
  ]
}

const REPEATS: Record<Repeat, string | null> = { none: null, daily: 'every day', weekdays: 'every weekday', weekly: 'every week', monthly: 'every month', yearly: 'every year' }
export const repeatLabel = (r: Repeat) => REPEATS[r]

/** "Fri 26 Dec" in the locale's order; the year only when it isn't this year's. */
function day(date: Date, now: Date, locale: string | undefined, zone: string) {
  const year = (d: Date) => d.toLocaleDateString('en-US', { year: 'numeric', timeZone: zone })
  return date.toLocaleDateString(locale, { weekday: 'short', day: 'numeric', month: 'short', year: year(date) === year(now) ? undefined : 'numeric', timeZone: zone })
}

/** The chip: "Fri 26 Dec, 18:00 · every week" at the due occurrence, else the next, else the first. */
export function reminderLabel(r: Reminder, view: ReminderView | null | undefined, now: Date, locale?: string, zone = deviceZone()) {
  const at = new Date(view?.dueAt ?? view?.nextAt ?? instantOf(r.at, r.zone))
  const time = at.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit', timeZone: zone })
  const missed = view?.missed
  return [`${day(at, now, locale, zone)}, ${time}`, repeatLabel(r.repeat), missed ? `missed ${missed} ${missed === 1 ? 'time' : 'times'}` : null]
    .filter(Boolean).join(' · ')
}

/** "Fri 26 Dec" for a `YYYY-MM-DD` due date. */
export function dueLabel(due: string, now = new Date(), locale?: string) {
  const date = new Date(`${due}T12:00Z`)
  return Number.isNaN(date.getTime()) ? due : day(date, now, locale, 'UTC')
}

export const chipTone = (view: ReminderView): Tone => (view.bucket === 'upcoming' ? 'plain' : view.bucket)

/** Amber today, red overdue, plain once the note is completed or dropped. */
export function dueTone(n: NoteSummary): Tone {
  if (n.meta.status === 'completed' || n.meta.status === 'dropped') return 'plain'
  return n.dueBucket === 'today' || n.dueBucket === 'overdue' ? n.dueBucket : 'plain'
}

/** Pinned first, then by due date, notes without one last, ties by the latest edit. */
export function byDue(a: NoteSummary, b: NoteSummary) {
  if (a.meta.pinned !== b.meta.pinned) return a.meta.pinned ? -1 : 1
  const x = a.meta.due || '~', y = b.meta.due || '~'
  return x < y ? -1 : x > y ? 1 : b.meta.updatedAt - a.meta.updatedAt
}

const DUE_GROUPS: [DueBucket | null, string][] = [['overdue', 'Overdue'], ['today', 'Today'], ['week', 'This week'], ['later', 'Later'], [null, 'No due date']]
export const dueGroupTitle = (b: DueBucket | null) => DUE_GROUPS.find(([x]) => x === b)![1]

/** Group by Due Date; empty groups are left out. */
export const dueSections = (notes: NoteSummary[]) =>
  DUE_GROUPS.map(([b]) => [b, notes.filter((n) => (n.dueBucket ?? null) === b)] as const).filter(([, n]) => n.length)

export const REMINDER_GROUPS: Record<ReminderBucket, string> = { overdue: 'Overdue', today: 'Today', upcoming: 'Upcoming' }

/** The Reminders list: Overdue oldest first, Today and Upcoming soonest first. */
export function reminderGroups(notes: NoteSummary[]) {
  return (['overdue', 'today', 'upcoming'] as const).map((b) => {
    const time = (n: NoteSummary) => (b === 'overdue' ? n.reminder!.dueAt : n.reminder!.nextAt) ?? 0
    return [b, notes.filter((n) => n.reminder?.bucket === b).sort((x, y) => time(x) - time(y))] as const
  }).filter(([, n]) => n.length)
}

/** Where "Remind me at 09:00 that day" starts: the saved choice with a due date, else on unless a reminder was set by hand. */
export const toggleStartsOn = (due: string | null | undefined, r: Reminder | null | undefined) =>
  due ? r?.fromDue === true : r?.fromDue !== false

/** What `set_due` gets: null for an untouched toggle on a note that had a due date, so what's Done stays Done. */
export const remindChoice = (toggle: boolean, due: string | null | undefined, r: Reminder | null | undefined) =>
  due && toggle === toggleStartsOn(due, r) ? null : toggle
