import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from 'solid-js'
import { api, type DiffLine, type NoteMeta, type NoteVersion } from '../api'
import { sinceLine, stillChosen, validAt, versionDays, versionSize, versionWho } from '../lib/history'
import { saves } from '../lib/saves'
import { Btn } from './ServerSync'

/** The core's `HISTORY_PAGE`: a page this long may have older versions after it. */
const PAGE = 200

const time = (at: number | null) => (validAt(at) ? new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : '—')
const row = { display: 'flex', 'align-items': 'center', gap: '8px', padding: '10px 14px' } as const

/** One note's versions. `revision` changes when the note does, and only then. */
export default function HistoryDialog(props: {
  note: NoteMeta
  revision: number
  onClose: () => void
  onRestored: (m: NoteMeta) => void
}) {
  let listEl!: HTMLDivElement
  const id = props.note.id
  const [versions, setVersions] = createSignal<NoteVersion[]>([])
  const [hasOlder, setHasOlder] = createSignal(false)
  const [chosen, setChosen] = createSignal<NoteVersion>()
  // The chosen version's text, and what changed from it to now.
  const [shown, setShown] = createSignal<{ text: string; lines: DiffLine[] }>()
  const [highlight, setHighlight] = createSignal(true)
  const [error, setError] = createSignal('')
  const [loaded, setLoaded] = createSignal(false)
  const [busy, setBusy] = createSignal(false)
  // Closed (or the note locked): late answers are ignored.
  let dropped = false
  // Loads of the list run one after another.
  let last = Promise.resolve()
  const queue = (op: () => Promise<void>) => (last = last.then(op))

  const show = async () => {
    const v = chosen()
    if (!v) return setShown(undefined)
    try {
      const [text, lines] = await Promise.all([api.versionText(id, v.version), api.versionChanges(id, v.version)])
      if (dropped || chosen()?.version !== v.version) return
      setShown({ text, lines })
      setError('')
    } catch (e) {
      if (!dropped) setError(String(e))
    }
  }

  const choose = (v: NoteVersion) => {
    if (chosen()?.version !== v.version) setShown(undefined)
    setChosen(v)
    show()
  }

  /** As many versions as were shown (and `more`), down to the chosen one. */
  const reload = async (more = 0) => {
    if (dropped) return
    await saves.flush(id)
    const want = versions().length + more
    const held = chosen()
    try {
      let list = await api.history(id)
      let older = list.length === PAGE
      // A chosen version that grew has a later time: read on until past it.
      const short = () => {
        if (list.length < want) return true
        const end = list[list.length - 1]?.at
        if (!held || held.at === null || end == null) return false
        return end >= held.at && !list.some((v) => v.version === held.version)
      }
      while (!dropped && older && short()) {
        const next = await api.history(id, list[list.length - 1].version)
        list = [...list, ...next]
        older = next.length === PAGE
      }
      if (dropped) return
      // Asked before the rows are rebuilt: that drops focus.
      const focused = listEl.contains(document.activeElement)
      setVersions(list)
      setHasOlder(older)
      setLoaded(true)
      setError('')
      const now = chosen()
      setChosen((now && stillChosen(now, list)) ?? list[0])
      // Focus goes (back) to the chosen version.
      if (focused) listEl.querySelector<HTMLElement>('[aria-current="true"]')?.focus({ preventScroll: true })
      await show()
    } catch (e) {
      if (!dropped) setError(String(e))
    }
  }

  const showOlder = () => queue(async () => {
    const end = versions()[versions().length - 1]?.version
    if (dropped || !hasOlder() || !end) return
    try {
      const next = await api.history(id, end)
      if (dropped) return
      setVersions((v) => [...v, ...next])
      setHasOlder(next.length === PAGE)
    } catch {
      // The cursor was refused: the list again, one page longer.
      await reload(PAGE)
    }
  })

  // A memo: each read restarts the idle lock, so only a change of the value reloads.
  const revision = createMemo(() => props.revision)
  createEffect(on(revision, () => { queue(() => reload()) }))

  const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') props.onClose() }
  onMount(() => { listEl.focus(); window.addEventListener('keydown', onKey) })
  onCleanup(() => { dropped = true; window.removeEventListener('keydown', onKey) })

  const restore = async () => {
    const v = chosen()
    if (!v) return
    setBusy(true)
    try {
      await saves.flush(id)
      props.onRestored(await api.restoreVersion(id, v.version))
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const copy = () => navigator.clipboard.writeText(shown()!.text).catch((e) => setError(String(e)))

  const canRestore = () => !!chosen() && chosen()!.version !== versions()[0]?.version
  const count = () => `${versions().length}${hasOlder() ? '+' : ''} ${versions().length === 1 && !hasOlder() ? 'version' : 'versions'}`
  const dayOf = (v: NoteVersion) => versionDays(versions()).find(([, list]) => list.includes(v))?.[0]
  const since = createMemo(() => sinceLine(shown()?.lines ?? []))

  // The backdrop closes on press: a text selection dragged out of the dialog must not close it.
  // The browser would then move the keyboard to what was pressed, which is nothing.
  return (
    <div onMouseDown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); props.onClose() } }}
      style={{ position: 'fixed', inset: 0, background: '#0008', display: 'flex', 'align-items': 'center', 'justify-content': 'center', 'z-index': 10 }}>
      <div role="dialog" aria-modal="true" aria-label="Version History"
        style={{ width: '760px', 'max-width': '94vw', height: '480px', 'max-height': '90vh', display: 'flex', 'flex-direction': 'column', overflow: 'hidden', background: 'var(--bg-raise)', border: '1px solid var(--line-strong)', 'border-radius': '10px' }}>
        <div style={{ ...row, 'border-bottom': '1px solid var(--line)' }}>
          <h2 style={{ margin: 0, 'font-size': '15px' }}>Version History</h2>
          <span style={{ color: 'var(--muted)', flex: 1, overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>
            {props.note.title || 'Untitled'}{loaded() ? ` · ${count()}` : ''}
          </span>
          <button class="icon-btn" aria-label="Close" onClick={props.onClose}>×</button>
        </div>
        <Show when={error()}><p role="alert" style={{ margin: 0, padding: '8px 14px', color: 'var(--coral)' }}>{error()}</p></Show>
        <div style={{ flex: 1, display: 'flex', 'min-height': 0 }}>
          <div ref={listEl} role="group" aria-label="Versions" tabindex="-1"
            style={{ width: '238px', 'flex-shrink': 0, overflow: 'auto', 'overflow-anchor': 'none', padding: '6px', 'border-right': '1px solid var(--line)' }}>
            <For each={versionDays(versions())}>{([day, list]) => (
              <>
                <h4 class="label" style={{ margin: '8px 8px 4px' }}>{day}</h4>
                <For each={list}>{(v) => (
                  <button class="row version" aria-current={chosen()?.version === v.version} onClick={() => choose(v)}>
                    <span aria-hidden="true" classList={{ agent: v.agent !== null }}>{v.agent !== null ? '✦' : '•'}</span>
                    <span style={{ flex: 1, 'min-width': 0 }}>{time(v.at)}<span class="label" style={{ display: 'block' }}>{versionWho(v)}</span></span>
                    <span class="label">{versionSize(v, !hasOlder() && v === versions()[versions().length - 1])}</span>
                  </button>
                )}</For>
              </>
            )}</For>
            <Show when={loaded() && !versions().length}><p class="label" style={{ padding: '0 8px' }}>No versions yet</p></Show>
            <Show when={hasOlder()}><button class="row" style={{ color: 'var(--blue)' }} onClick={showOlder}>Show older versions</button></Show>
          </div>
          <div style={{ flex: 1, 'min-width': 0, display: 'flex', 'flex-direction': 'column' }}>
            <Show when={chosen()}>{(v) => (
              <div style={{ ...row, 'flex-wrap': 'wrap' }}>
                <span>{dayOf(v())}, {time(v().at)}
                  <Show when={shown()?.lines.some((l) => l.kind !== 'same')}> · <b style={{ color: 'var(--teal)' }}>{since().added}</b> <b style={{ color: 'var(--coral)' }}>{since().removed}</b></Show>
                </span>
                <label style={{ 'margin-left': 'auto', display: 'flex', gap: '6px', 'align-items': 'center' }}>
                  <input type="checkbox" checked={highlight()} onChange={(e) => setHighlight(e.currentTarget.checked)} style={{ 'accent-color': 'var(--accent)' }} />
                  Highlight changes since this version
                </label>
              </div>
            )}</Show>
            <div style={{ flex: 1, overflow: 'auto', padding: '0 14px 10px', 'font-family': 'var(--mono)', 'font-size': '12px', 'white-space': 'pre-wrap', 'overflow-wrap': 'anywhere' }}>
              <Show when={shown()}>{(s) => (
                <Show when={highlight()} fallback={s().text}>
                  <For each={s().lines}>{(l) => (
                    <div class="df" classList={{ a: l.kind === 'added', d: l.kind === 'removed' }}>
                      <i>{l.kind === 'added' ? '+' : l.kind === 'removed' ? '−' : ''}</i><span>{l.text}</span>
                    </div>
                  )}</For>
                </Show>
              )}</Show>
            </div>
          </div>
        </div>
        <div style={{ ...row, 'border-top': '1px solid var(--line)' }}>
          <span class="label" style={{ flex: 1 }}>Restoring keeps today's text as a new version, so nothing is lost.</span>
          <Btn disabled={!shown()} onClick={copy}>Copy Text</Btn>
          <Btn onClick={props.onClose}>Done</Btn>
          <Btn primary disabled={!canRestore() || busy()} onClick={restore}>Restore This Version</Btn>
        </div>
      </div>
    </div>
  )
}
