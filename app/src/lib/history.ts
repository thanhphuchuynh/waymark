// Labels for Version History, with the same results as the Mac app's (WaymarkKit/History.swift).
import type { DiffLine, NoteVersion } from '../api'

/** The chosen version in a new list: the same one, or, when it grew and has a new token, the
 * oldest one at or after its time. */
export function stillChosen(old: NoteVersion, list: NoteVersion[]): NoteVersion | undefined {
  const same = list.find((v) => v.version === old.version)
  if (same || old.at === null) return same
  return list.filter((v) => v.at !== null && v.at >= old.at!).pop()
}

/** 1970 to the end of 9999: past that, a time isn't to be trusted. */
export const validAt = (at: number | null): at is number => at !== null && at >= 0 && at < 253_402_300_800_000

/** `versions` under "Today", "Yesterday" and dates, in the order each day first appears. A time
 * that is missing or outside the calendar is "No date", or "Earlier" for the oldest version. */
export function versionDays(versions: NoteVersion[], now = new Date(), locale?: string): [string, NoteVersion[]][] {
  const today = now.toDateString()
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1).toDateString()
  // One group per day, even when a wrong clock splits it: a Map keeps the order of first appearance.
  const days = new Map<string, NoteVersion[]>()
  versions.forEach((v, i) => {
    let day = i === versions.length - 1 ? 'Earlier' : 'No date'
    if (validAt(v.at)) {
      const d = new Date(v.at)
      day = d.toDateString() === today ? 'Today' : d.toDateString() === yesterday ? 'Yesterday'
        : d.toLocaleDateString(locale, { day: 'numeric', month: 'short', year: 'numeric' })
    }
    const group = days.get(day)
    if (group) group.push(v)
    else days.set(day, [v])
  })
  return [...days]
}

const SOURCES: Record<string, string> = { applenotes: 'Apple Notes', folder: 'Markdown files' }

export function versionWho(v: NoteVersion) {
  if (v.agent !== null) return `${v.agent} · agent edit`
  if (v.import !== null) return `Imported from ${SOURCES[v.import] ?? v.import.charAt(0).toUpperCase() + v.import.slice(1)}`
  return v.device ? `You on ${v.device}` : 'You'
}

const lines = (n: number) => (n === 1 ? 'line' : 'lines')

/** `oldest`: the note's first version (not just the oldest one loaded). */
export function versionSize({ added: a, removed: r }: NoteVersion, oldest: boolean) {
  if (oldest) return 'created'
  if (!a && !r) return 'no change'
  if (!r) return `+${a} ${lines(a)}`
  if (!a) return `−${r} ${lines(r)}`
  return `+${a} −${r} lines`
}

export function sinceLine(diff: DiffLine[]) {
  const added = diff.filter((l) => l.kind === 'added').length
  const removed = diff.filter((l) => l.kind === 'removed').length
  return { added: `+${added} ${lines(added)} added since`, removed: `−${removed} removed` }
}
