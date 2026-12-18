import { invoke } from '@tauri-apps/api/core'
import type { ChangeSet } from '@codemirror/state'
import { api, type NoteMeta } from '../api'
import { toTextChanges } from './changes'

// One save queue per note, shared by every pane showing it, so edits reach the Vault
// in the order they were typed whichever pane they came from.
type Session = { pending: ChangeSet | null; title?: string; timer?: number; queue: Promise<void>; gen: number }

const sessions = new Map<string, Session>()
const saved = new Set<(m: NoteMeta) => void>()
const failed = new Set<(id: string, err: unknown) => void>()
const DELAY = 300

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
        if (pending) m = await api.applyEdit(id, toTextChanges(pending))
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
  onSaved(f: (m: NoteMeta) => void) { saved.add(f); return () => { saved.delete(f) } },
  onFailed(f: (id: string, err: unknown) => void) { failed.add(f); return () => { failed.delete(f) } },
  /** Tests only. */
  reset() { sessions.forEach((s) => clearTimeout(s.timer)); sessions.clear(); saved.clear(); failed.clear() },
}

/** The Rust side holds the window open on close/quit and asks for this; it exits after a 2 s cap regardless. */
export async function flushThenExit() {
  await saves.flushAll()
  await invoke('exit_app')
}
