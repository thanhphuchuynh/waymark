import { createEffect, createSignal, For, on, onMount, Show } from 'solid-js'
import { api, type NoteSummary } from '../api'

/** `hint`: its key, as this system writes it. */
export type Command = { label: string; hint?: string; run: () => void }
type Item = { kind: 'note'; note: NoteSummary } | { kind: 'cmd'; cmd: Command }

/** `onClose` gets what was chosen, to be done once it is closed. */
export default function Palette(props: { commands: Command[]; onOpen: (id: string) => void; onClose: (run?: () => unknown) => void }) {
  let input!: HTMLInputElement
  const [q, setQ] = createSignal('')
  const [hits, setHits] = createSignal<NoteSummary[]>([])
  const [active, setActive] = createSignal(0)
  let timer: number | undefined
  let seq = 0

  onMount(() => input.focus())
  createEffect(on(q, (text) => {
    clearTimeout(timer)
    const mine = ++seq
    timer = window.setTimeout(async () => {
      const res = text.trim() ? await api.search(text).catch(() => []) : []
      if (mine === seq) { setHits(res); setActive(0) }
    }, 120)
  }))

  const items = (): Item[] => [
    ...props.commands.filter((c) => c.label.toLowerCase().includes(q().trim().toLowerCase())).map((cmd) => ({ kind: 'cmd' as const, cmd })),
    ...hits().map((note) => ({ kind: 'note' as const, note })),
  ]
  const choose = (it?: Item) => {
    if (it) props.onClose(it.kind === 'cmd' ? it.cmd.run : () => props.onOpen(it.note.meta.id))
  }
  const onKey = (e: KeyboardEvent) => {
    const n = items().length
    if (e.key === 'Escape') props.onClose()
    else if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => (n ? (a + 1) % n : 0)) }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => (n ? (a - 1 + n) % n : 0)) }
    else if (e.key === 'Enter') { e.preventDefault(); choose(items()[active()]) }
  }

  return (
    <div onClick={() => props.onClose()} style={{ position: 'fixed', inset: 0, background: 'rgba(5,6,8,0.55)', display: 'flex', 'justify-content': 'center', 'padding-top': '12vh', 'z-index': 10 }}>
      <div role="dialog" aria-label="Command palette" onClick={(e) => e.stopPropagation()}
        style={{ width: 'min(600px, 90vw)', 'max-height': '60vh', display: 'flex', 'flex-direction': 'column', background: '#171a20', border: '1px solid var(--line-strong)', 'border-radius': '12px', 'box-shadow': '0 24px 64px rgba(0,0,0,0.5)', overflow: 'hidden' }}>
        <input ref={input} value={q()} onInput={(e) => setQ(e.currentTarget.value)} onKeyDown={onKey} aria-label="Search notes and commands"
          placeholder='Search notes or run a command — try tag:rust "change files"'
          style={{ height: '48px', padding: '0 16px', background: 'none', border: 0, 'border-bottom': '1px solid var(--line)', 'font-size': '15px', outline: 'none' }} />
        <ul role="listbox" style={{ margin: 0, padding: '6px', 'list-style': 'none', overflow: 'auto' }}>
          <For each={items()}>{(it, i) => (
            <li role="option" aria-selected={i() === active()}>
              <button onClick={() => choose(it)} onMouseEnter={() => setActive(i())}
                style={{ width: '100%', display: 'flex', 'flex-direction': 'column', gap: '2px', padding: '8px 10px', 'border-radius': '7px', 'text-align': 'left', background: i() === active() ? 'var(--bg-sel)' : 'transparent' }}>
                <Show when={it.kind === 'note'} fallback={
                  <span style={{ display: 'flex', gap: '12px', 'align-items': 'baseline' }}>
                    <span style={{ flex: 1, color: 'var(--accent)' }}>{(it as { cmd: Command }).cmd.label}</span>
                    <Show when={(it as { cmd: Command }).cmd.hint}>{(hint) => (
                      <span style={{ 'font-family': 'var(--mono)', 'font-size': '11px', color: 'var(--faint)' }}>{hint()}</span>
                    )}</Show>
                  </span>}>
                  <span style={{ 'font-weight': 600 }}>{(it as { note: NoteSummary }).note.meta.title || 'Untitled'}</span>
                  <Show when={(it as { note: NoteSummary }).note.foundIn}>{(found) => (
                    <span style={{ 'font-size': '11px', color: 'var(--faint)' }}>Found in {found()}</span>
                  )}</Show>
                  <span style={{ 'font-size': '12px', color: 'var(--muted)', overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{(it as { note: NoteSummary }).note.snippet}</span>
                </Show>
              </button>
            </li>
          )}</For>
          <Show when={q().trim() && !items().length}><li style={{ padding: '10px', color: 'var(--faint)' }}>No matches.</li></Show>
        </ul>
      </div>
    </div>
  )
}
