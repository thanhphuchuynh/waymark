import type { ChangeSet } from '@codemirror/state'
import { api, type NoteMeta } from '../api'
import { applyChanges, toTextChanges } from './changes'

// One save queue per note, shared by every pane showing it, so edits reach the Vault
// in the order they were typed whichever pane they came from.
// `version`: the core's version token for the text the editor shows minus `pending`.
// `body`: that text as the core has it, kept only while it has Windows line ends (see toTextChanges).
type Session = { pending: ChangeSet | null; title?: string; timer?: number; queue: Promise<void>; gen: number; version?: string; body?: string }

const sessions = new Map<string, Session>()
const saved = new Set<(m: NoteMeta) => void>()
const failed = new Set<(id: string, err: unknown) => void>()
const held = new Set<() => void>()
// The core keeps edits in memory and writes them to disk itself (and at quit), so send at once;
// the 0 ms tick only merges keystrokes that arrive while a save is in flight.
const DELAY = 0

const session = (id: string) => {
  let s = sessions.get(id)
  if (!s) sessions.set(id, (s = { pending: null, queue: Promise.resolve(), gen: 0 }))
  return s
}
const schedule = (id: string, s: Session) => {
  clearTimeout(s.timer)
  s.timer = window.setTimeout(() => saves.flush(id), DELAY)
}

export const saves = {
  edit(id: string, changes: ChangeSet) {
    const s = session(id)
    s.pending = s.pending ? s.pending.compose(changes) : changes
    schedule(id, s)
  },
  title(id: string, title: string) {
    const s = session(id)
    s.title = title
    schedule(id, s)
  },
  /** Called when a pane loads the note: later edits are relative to this version. */
  setVersion(id: string, version: string, body: string) {
    const s = session(id)
    s.version = version
    s.body = body.includes('\r\n') ? body : undefined
  },
  /** Notes that locked or are gone: no text of them stays here once the saves that need it are through.
   * Close their panes in the same step: one that is still open can load the note, and its text is back. */
  forget(ids: string[]) {
    for (const id of ids) {
      saves.flush(id)
      const s = sessions.get(id)
      if (s) s.queue = s.queue.then(() => { s.body = undefined })
    }
  },
  /** Unsent edits, relative to the last body sent to the Vault. */
  pending: (id: string) => sessions.get(id)?.pending ?? null,
  flush(id: string): Promise<void> {
    const s = sessions.get(id)
    if (!s) return Promise.resolve()
    clearTimeout(s.timer)
    const { pending, title, gen } = s
    s.pending = null
    s.title = undefined
    if (!pending && title === undefined) return s.queue
    s.queue = s.queue.then(async () => {
      if (gen !== s.gen) return // built on a save that failed: its offsets no longer match
      try {
        let m: NoteMeta | undefined
        if (pending) {
          const sent = s.body, changes = toTextChanges(pending, sent) // a reload can replace s.body before the answer
          const r = await api.applyEdit(id, changes, s.version)
          s.version = r.version
          s.body = sent === undefined ? undefined : applyChanges(sent, changes)
          m = r.meta
          if (r.held) held.forEach((f) => f())
        }
        if (title !== undefined) m = await api.setTitle(id, title)
        if (m) saved.forEach((f) => f(m!))
      } catch (e) {
        s.gen++
        s.pending = null
        s.title = undefined
        clearTimeout(s.timer)
        failed.forEach((f) => f(id, e))
      }
    })
    return s.queue
  },
  flushAll: () => Promise.all([...sessions.keys()].map((id) => saves.flush(id))).then(() => {}),
  /** Sends everything still held; the first failure, or null. */
  async flushAllReporting(): Promise<string | null> {
    let lost: string | null = null
    const off = saves.onFailed((_, e) => { lost ??= String(e) })
    await saves.flushAll()
    off()
    return lost
  },
  /** Held typing goes first: once locked, the Vault refuses it. */
  lockNow: () => saves.flushAll().then(() => api.lockNow()),
  onSaved(f: (m: NoteMeta) => void) { saved.add(f); return () => { saved.delete(f) } },
  onFailed(f: (id: string, err: unknown) => void) { failed.add(f); return () => { failed.delete(f) } },
  /** Typing was kept for a note that is locked now. */
  onHeld(f: () => void) { held.add(f); return () => { held.delete(f) } },
  /** Tests only. */
  reset() { sessions.forEach((s) => clearTimeout(s.timer)); sessions.clear(); saved.clear(); failed.clear(); held.clear() },
}

