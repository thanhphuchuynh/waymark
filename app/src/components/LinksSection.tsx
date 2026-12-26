import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from 'solid-js'
import { api, isGone, type Backlink } from '../api'
import { saves } from '../lib/saves'
import { RELOAD_EVENT } from './EditorPane'
import { ago } from './Sidebar'

const SHOWN = 20
/** The core's `MENTIONS_MAX`: a list this long may leave some out. */
const MENTIONS_MAX = 200

/** The notes that link to this one, then those that only say its title. */
export default function LinksSection(props: {
  id: string
  title: string
  revision: number
  books: { id: string; label: string }[]
  /** Locked notes: their cards go at once, whatever the last load said. */
  locked?: ReadonlySet<string>
  onOpen: (id: string) => void
  onError: (e: unknown) => void
}) {
  // Undefined until a load answers: a list not loaded is not an empty one.
  const [linked, setLinked] = createSignal<Backlink[]>()
  const [mentions, setMentions] = createSignal<Backlink[]>()
  const [allLinked, setAllLinked] = createSignal(false)
  const [allMentions, setAllMentions] = createSignal(false)
  // Rows taken out by Link, so that a second press can't link a second place.
  const [hidden, setHidden] = createSignal<string[]>([])
  // Links that are over: the next list asked for says whether the row is still there.
  let settled: string[] = []
  let seq = 0
  let timer: number | undefined
  // Removed from the page: nothing more is asked for, and the props may be stale.
  let gone = false

  const load = async () => {
    const mine = ++seq
    const id = props.id
    const done = settled
    // Backlinks first: the mentions scan the whole vault.
    try {
      const r = await api.backlinks(id)
      if (mine !== seq) return
      setLinked(r)
    } catch (e) {
      if (mine !== seq || isGone(e)) return // gone: the app closes the note, and says what there is to say
      props.onError(e)
    }
    try {
      const r = await api.unlinkedMentions(id)
      if (mine !== seq) return
      setMentions(r)
      settled = settled.filter((x) => !done.includes(x))
      setHidden((h) => h.filter((x) => !done.includes(x)))
    } catch (e) {
      if (mine === seq && !isGone(e)) props.onError(e)
    }
  }

  // Memos: the effect must run when a value changes, not whenever something behind a prop does.
  const id = createMemo(() => props.id)
  const title = createMemo(() => props.title)
  const revision = createMemo(() => props.revision)
  let shown: string | undefined
  createEffect(on([id, title, revision], () => {
    seq++
    clearTimeout(timer)
    if (shown !== id()) {
      shown = id()
      setLinked(undefined); setMentions(undefined); setAllLinked(false); setAllMentions(false)
    }
    // A moment first, so that going through a list of notes asks once.
    timer = window.setTimeout(load, 250)
  }))
  onCleanup(() => { gone = true; seq++; clearTimeout(timer) })

  const link = async (src: string) => {
    const target = props.id
    setHidden((h) => [...h, src])
    try {
      await saves.flush(src)
      await api.linkMention(src, target)
      window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id: src } }))
    } catch (e) {
      props.onError(e)
    }
    if (gone) return
    settled = [...settled, src]
    await load()
  }

  const open = (l: Backlink) => !props.locked?.has(l.id)
  const links = () => linked()?.filter(open)
  const rest = () => mentions()?.filter((m) => open(m) && !hidden().includes(m.id)) ?? []
  const name = (l: Backlink) => l.title || 'Untitled'
  const card = (l: Backlink) => (
    <button class="links-card" onClick={() => props.onOpen(l.id)}>
      <b>{name(l)}</b>
      <span class="label">{props.books.find((b) => b.id === l.notebookId)?.label ?? 'Unfiled'} · {ago(l.updatedAt)}</span>
      <span style={{ color: 'var(--muted)' }}>{l.before}<mark>{l.hit}</mark>{l.after}</span>
    </button>
  )
  const showAll = (count: number, all: boolean, set: (v: boolean) => void) => (
    <Show when={count > SHOWN && !all}>
      <button style={{ color: 'var(--blue)', 'align-self': 'flex-start' }} onClick={() => set(true)}>Show all {count}</button>
    </Show>
  )

  return (
    <div style={{ display: 'flex', 'flex-direction': 'column', gap: '8px', 'border-top': '1px solid var(--line)', 'padding-top': '12px' }}>
      <Show when={links()?.length}>
        <b>{links()!.length === 1 ? 'Linked from 1 note' : `Linked from ${links()!.length} notes`}</b>
        <For each={allLinked() ? links() : links()!.slice(0, SHOWN)}>{(l) => <div class="links-row">{card(l)}</div>}</For>
        {showAll(links()!.length, allLinked(), setAllLinked)}
      </Show>
      <Show when={rest().length}>
        <b>Mentioned without a link · {rest().length}{rest().length >= MENTIONS_MAX ? '+' : ''}</b>
        <For each={allMentions() ? rest() : rest().slice(0, SHOWN)}>{(l) => (
          <div class="links-row mention">
            {card(l)}
            <button class="field" style={{ 'align-self': 'flex-start' }} aria-label={`Link the mention in ${name(l)}`} onClick={() => link(l.id)}>Link</button>
          </div>
        )}</For>
        {showAll(rest().length, allMentions(), setAllMentions)}
      </Show>
      <Show when={links()?.length === 0 && mentions() && !rest().length && !hidden().length}>
        <span class="label">No notes link here yet</span>
      </Show>
    </div>
  )
}
