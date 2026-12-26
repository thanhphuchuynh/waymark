import { type Accessor, createSignal } from 'solid-js'
import { api, isGone, type LinkEdit } from '../api'
import { saves } from './saves'

/** Under the title after a rename: the question about the links to the old title, then what Update Links did.
 * `pane`: where the title was typed. */
export type RenameBarState = { id: string; pane: string; from: string; phase: 'ask' | 'updating' | 'done'; notes: number; edits: LinkEdit[] }

/** `open`: the note in the bar's pane. The question names the new title too when that is another one. */
export function renameLine(b: RenameBarState, open: string | undefined, newTitle: string, lockedNotes: boolean): string {
  if (b.phase === 'done') {
    const n = b.edits.reduce((sum, e) => sum + e.undo.length, 0)
    return `Updated ${n} ${n === 1 ? 'link' : 'links'}`
  }
  return `${b.notes} ${b.notes === 1 ? 'note links' : 'notes link'} to “${b.from}”${open === b.id || !newTitle ? '' : `, now “${newTitle}”`}.`
    + (lockedNotes ? " Locked notes aren't checked." : '')
}

const UNDO_SHOWN = 10_000

/** The links to a note that was renamed here, as in the Mac app (Browser.titleDone). `changed`: these notes have another text now. */
export function createRename(on: { changed: (ids: string[]) => void; fail: (e: unknown) => void }): {
  bar: Accessor<RenameBarState | undefined>
  /** Something was typed in the title of `id`, which was `before` until then. */
  typed(id: string, before: string): void
  /** The title of `id` was left: asks about the links to the title it had, or changes them, as the vault is set. */
  left(id: string, pane: string): Promise<void>
  /** `shown`: the bar whose button was pressed. The question can be about another note by now, which this doesn't answer. */
  update(shown?: RenameBarState): Promise<void>
  /** The time of the one that is shown can have run out during the press. */
  undo(shown?: RenameBarState): Promise<void>
  dismiss(shown?: RenameBarState): void
  /** The note was deleted for good. */
  gone(id: string): void
  /** The app closes, maybe with the cursor still in a title. */
  finish(): Promise<void>
} {
  const [bar, setBar] = createSignal<RenameBarState>()
  // The title each note had before the first letter that no answer counted yet. `change` tells whether more was typed since.
  const renamed = new Map<string, { from: string; change: number }>()
  let changes = 0
  // One after another.
  let queue = Promise.resolve()
  const next = (run: () => Promise<void>) => (queue = queue.then(run))
  const isUpdating = (id: string) => bar()?.id === id && bar()!.phase === 'updating'
  const endQuestion = (id: string) => { if (bar()?.id === id && bar()!.phase === 'ask') setBar() }
  const show = (b: RenameBarState) => {
    // Takes the place of a question about another note, as Not Now would.
    const last = bar()
    if (last && last.id !== b.id) renamed.delete(last.id)
    setBar(b)
  }
  const showDone = (b: RenameBarState) => {
    show(b)
    setTimeout(() => { if (bar() === b) setBar() }, UNDO_SHOWN)
  }
  const forget = (id: string, change?: number) => { if (renamed.get(id)?.change === change) renamed.delete(id) }
  const linksChanged = (edits: LinkEdit[], id: string, change?: number) => {
    // That rename is over: the next one by an agent or a sync isn't the person's. A title typed on
    // meanwhile counts from what the links say now.
    forget(id, change)
    const r = renamed.get(id)
    if (r) r.from = edits[0].title
    on.changed(edits.map((e) => e.id))
  }
  const gone = (id: string) => { endQuestion(id); renamed.delete(id) }
  const some = (edits: LinkEdit[]) => edits.filter((e) => e.undo.length)

  const left = (id: string, pane: string) => { const was = renamed.get(id)?.change; return next(async () => {
    if (!renamed.has(id)) return
    const lost = await saves.flushAllReporting()
    // Typed on since: that rename isn't over, and ends when the title is left again.
    const r = renamed.get(id)
    if (!r || r.change !== was) return
    const { from, change } = r
    try {
      const found = await api.renamed(id, from)
      if (!found) return endQuestion(id)
      const edits = some(found.edits), b: RenameBarState = { id, pane, from, phase: 'ask', notes: found.ask, edits }
      if (edits.length) {
        showDone({ ...b, phase: 'done' })
        linksChanged(edits, id, change)
      } else if (found.ask > 0) {
        // Not Now or typed on meanwhile; and an update asked for meanwhile comes next.
        if (renamed.get(id)?.change === change && !isUpdating(id)) show(b)
      } else {
        endQuestion(id)
        forget(id, change)
      }
    } catch (e) {
      if (isGone(e)) gone(id)
      else if (!lost) on.fail(e) // else said already
    }
  }) }

  return {
    bar,
    typed(id, before) { renamed.set(id, { from: renamed.get(id)?.from ?? before, change: ++changes }) },
    left,
    gone,
    async update(shown = bar()) {
      const b = bar()
      if (b?.phase !== 'ask' || b.id !== shown?.id) return
      const { id, from } = b
      setBar({ ...b, phase: 'updating' })
      await next(async () => {
        const change = renamed.get(id)?.change
        await saves.flushAll() // typing in the linking notes goes first
        try {
          const edits = some(await api.renameLinks(id, from))
          if (edits.length) {
            if (isUpdating(id)) showDone({ ...b, phase: 'done', edits })
            return linksChanged(edits, id, change)
          }
          // Nothing links there now, no link can hold this title yet, or what does can't be read.
          const found = await api.renamed(id, from)
          if (found && found.ask > 0) throw "The notes that link to it can't be changed."
          if (isUpdating(id)) setBar()
          if (found) forget(id, change)
        } catch (e) {
          on.fail(e)
          if (isUpdating(id)) setBar(isGone(e) ? undefined : b)
        }
      })
    },
    /** Puts the links back as they were spelled, and keeps what was typed since. */
    async undo(b = bar()) {
      if (b?.phase !== 'done') return
      if (bar() === b) setBar() // at once: a second press has nothing to undo
      await next(async () => {
        await saves.flushAll()
        try { on.changed(await api.undoRenameLinks(b.edits)) } catch (e) {
          on.fail(e)
          if (!bar()) showDone(b)
        }
      })
    },
    dismiss(shown = bar()) {
      const b = bar()
      if (b?.phase !== 'ask' || b.id !== shown?.id) return
      renamed.delete(b.id)
      setBar()
    },
    async finish() {
      // Only with Always update does the rename end there: nobody would see a question.
      if (renamed.size && await api.onRename().catch(() => 'ask') === 'always') renamed.forEach((_, id) => left(id, ''))
      await queue
    },
  }
}
