import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, Show } from 'solid-js'
import { api, type NoteMeta, type NoteSummary, type Status } from '../api'
import { remindChoice, toggleStartsOn } from '../lib/reminders'
import { keysOf } from '../lib/shortcuts'
import { Chips } from './ReminderPanel'
import { outline } from '../lib/tree'
import { ago, STATUS_ROWS } from './Sidebar'

export const GOTO_EVENT = 'waymark:goto-line'
/** Due Date…: show the Info tab and focus the date field. */
export const DUE_EVENT = 'waymark:due'

export default function InfoPanel(props: {
  meta?: NoteMeta
  /** The open note's row in the lists, for what its reminder and due date are doing now. */
  summary?: NoteSummary
  onRemind: (m: NoteMeta) => void
  /** Lock Note, or Remove Lock on a locked one. */
  onLock?: (m: NoteMeta) => void
  /** Version History…, when the note's text may be shown. */
  onHistory?: (m: NoteMeta) => void
  /** Backlinks, under the outline. */
  links?: JSX.Element
  body: string
  books: { id: string; label: string }[]
  onSaved: (m: NoteMeta) => void
  onError: (e: unknown) => void
}) {
  const [tab, setTab] = createSignal<'info' | 'outline'>('info')
  const [tagDraft, setTagDraft] = createSignal('')
  const update = (patch: Parameters<typeof api.updateMeta>[1]) => {
    if (props.meta) api.updateMeta(props.meta.id, patch).then(props.onSaved).catch(props.onError)
  }
  const addTags = () => {
    const extra = tagDraft().split(',').map((s) => s.trim()).filter(Boolean)
    setTagDraft('')
    if (extra.length && props.meta) update({ tags: [...props.meta.tags, ...extra] })
  }
  // The due date and toggle are a draft until saved, and start again when the saved ones change.
  const saved = createMemo(() => `${props.meta?.id}|${props.meta?.due}|${props.meta?.reminder?.fromDue}`)
  const [due, setDue] = createSignal('')
  const [remind, setRemind] = createSignal(true)
  createEffect(on(saved, () => {
    setDue(props.meta?.due ?? '')
    setRemind(toggleStartsOn(props.meta?.due, props.meta?.reminder))
  }))
  const dirty = () => !!due() && (due() !== props.meta?.due || remind() !== toggleStartsOn(props.meta.due, props.meta.reminder))
  const saveDue = (date: string | null) => {
    const m = props.meta
    if (m) api.setDue(m.id, date, date ? remindChoice(remind(), m.due, m.reminder) : null).then(props.onSaved).catch(props.onError)
  }
  let dueInput: HTMLInputElement | undefined
  const onDue = () => { setTab('info'); dueInput?.focus() }
  window.addEventListener(DUE_EVENT, onDue)
  onCleanup(() => window.removeEventListener(DUE_EVENT, onDue))
  const tabBtn = (id: 'info' | 'outline', label: string) => (
    <button aria-pressed={tab() === id} onClick={() => setTab(id)}
      style={{ height: '26px', padding: '0 10px', 'border-radius': '6px', 'font-size': '12px', background: tab() === id ? 'var(--bg-hover)' : 'none', color: tab() === id ? 'var(--text)' : 'var(--muted)' }}>{label}</button>
  )

  return (
    <aside aria-label="Note details" class="info-panel" style={{ 'flex-shrink': 0, display: 'flex', 'flex-direction': 'column', background: 'var(--bg)', 'border-left': '1px solid var(--line)', 'min-height': 0 }}>
      <div style={{ height: '38px', 'flex-shrink': 0, display: 'flex', 'align-items': 'center', gap: '4px', padding: '0 8px', 'border-bottom': '1px solid var(--line)' }}>
        {tabBtn('info', 'Info')}{tabBtn('outline', 'Outline')}
      </div>
      <Show when={props.meta} fallback={<p class="label" style={{ padding: '14px', margin: 0 }}>No note open.</p>}>
        {(m) => (
          <div style={{ flex: 1, overflow: 'auto', padding: '14px', display: 'flex', 'flex-direction': 'column', gap: '16px', 'font-size': '12px' }}>
            <Show when={tab() === 'info'} fallback={<>
              <For each={outline(props.body)} fallback={<span class="label">No headings.</span>}>{(h) => (
                <button style={{ 'text-align': 'left', 'padding-left': `${(h.level - 1) * 12}px`, color: h.level === 1 ? 'var(--text)' : 'var(--text-2)' }}
                  onClick={() => window.dispatchEvent(new CustomEvent(GOTO_EVENT, { detail: { id: m().id, line: h.line } }))}>{h.text}</button>
              )}</For>
              {props.links}
            </>}>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
                <span class="label" aria-hidden="true">Status</span>
                <select class="field" aria-label="Status" value={m().status ?? ''} onChange={(e) => update({ status: (e.currentTarget.value || null) as Status | null })}>
                  <option value="">No status</option>
                  <For each={STATUS_ROWS}>{(s) => <option value={s.status}>{s.name}</option>}</For>
                </select>
              </div>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px', 'align-items': 'flex-start' }}>
                <Show when={!m().template}>
                  <Chips note={{ ...props.summary, snippet: '', meta: m() }}
                    onEdit={m().trashed ? undefined : () => props.onRemind(m())}
                    onRemove={m().trashed ? undefined : () => api.clearReminder(m().id).then(props.onSaved).catch(props.onError)} />
                </Show>
                <Show when={!m().trashed && !m().template}>
                  <button class="field" title={`Remind Me… (${keysOf('remind')})`} onClick={() => props.onRemind(m())}>Remind Me…</button>
                  <span class="label" aria-hidden="true">Due date</span>
                  <input ref={dueInput} type="date" class="field" aria-label="Due date" title={`Due Date… (${keysOf('due')})`} style={{ width: '100%' }} value={due()} onInput={(e) => setDue(e.currentTarget.value)} />
                  <label style={{ display: 'flex', gap: '6px', 'align-items': 'flex-start' }}>
                    <input type="checkbox" checked={remind()} onChange={(e) => setRemind(e.currentTarget.checked)} />
                    Remind me at 09:00 that day
                  </label>
                  <Show when={dirty()}><button class="field" style={{ color: 'var(--accent)' }} onClick={() => saveDue(due())}>Set Due Date</button></Show>
                  <Show when={m().due}><button class="field" onClick={() => saveDue(null)}>Remove Due Date</button></Show>
                </Show>
              </div>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
                <span class="label">Tags</span>
                <div style={{ display: 'flex', 'flex-wrap': 'wrap', gap: '6px' }}>
                  <For each={m().tags}>{(t) =>
                    <button class="pill" aria-label={`Remove tag ${t}`} onClick={() => update({ tags: m().tags.filter((x) => x !== t) })}>#{t} ×</button>}</For>
                  <label style={{ display: 'flex' }}>
                    <span class="sr-only">Add tags</span>
                    <input value={tagDraft()} placeholder="+ tag" onInput={(e) => setTagDraft(e.currentTarget.value)}
                      onKeyDown={(e) => { if (e.key === 'Enter') addTags() }} onBlur={addTags}
                      class="pill" style={{ width: '80px', 'border-style': 'dashed', outline: 'none' }} />
                  </label>
                </div>
              </div>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
                <span class="label" aria-hidden="true">Notebook</span>
                <select class="field" aria-label="Notebook" value={m().notebookId ?? ''} onChange={(e) => update({ notebookId: e.currentTarget.value || null })}>
                  <option value="">Unfiled</option>
                  <For each={props.books}>{(b) => <option value={b.id}>{b.label}</option>}</For>
                </select>
              </div>
              <button class="field" aria-pressed={m().pinned} onClick={() => update({ pinned: !m().pinned })}
                style={{ 'align-self': 'flex-start', color: m().pinned ? 'var(--accent)' : 'var(--text-2)' }}>{m().pinned ? 'Pinned' : 'Pin to top'}</button>
              <Show when={!m().trashed}>
                <Show when={!m().template}>
                  <button class="field" style={{ 'align-self': 'flex-start' }} onClick={() => props.onLock?.(m())}>{m().locked ? 'Remove Lock' : 'Lock Note'}</button>
                </Show>
                <Show when={!m().locked}>
                  <button class="field" style={{ 'align-self': 'flex-start' }} onClick={() => api.setTemplate(m().id, !m().template).then(props.onSaved).catch(props.onError)}>
                    {m().template ? 'Stop Using as Template' : 'Make Template'}
                  </button>
                </Show>
                <Show when={props.onHistory}>
                  <button class="field" style={{ 'align-self': 'flex-start' }} onClick={() => props.onHistory!(m())}>Version History…</button>
                </Show>
              </Show>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '4px' }}>
                <span class="label">Updated</span><span>{ago(m().updatedAt)}{ago(m().updatedAt).match(/^\d/) ? ' ago' : ''}</span>
                <span class="label" style={{ 'margin-top': '6px' }}>Created</span><span>{new Date(m().createdAt).toLocaleDateString()}</span>
              </div>
            </Show>
          </div>
        )}
      </Show>
    </aside>
  )
}
