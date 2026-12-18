import { createSignal, For, Show } from 'solid-js'
import { api, type NoteMeta, type Status } from '../api'
import { outline } from '../lib/tree'
import { ago, STATUS_ROWS } from './Sidebar'

export const GOTO_EVENT = 'waymark:goto-line'

export default function InfoPanel(props: {
  meta?: NoteMeta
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
            <Show when={tab() === 'info'} fallback={
              <For each={outline(props.body)} fallback={<span class="label">No headings.</span>}>{(h) => (
                <button style={{ 'text-align': 'left', 'padding-left': `${(h.level - 1) * 12}px`, color: h.level === 1 ? 'var(--text)' : 'var(--text-2)' }}
                  onClick={() => window.dispatchEvent(new CustomEvent(GOTO_EVENT, { detail: { id: m().id, line: h.line } }))}>{h.text}</button>
              )}</For>}>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
                <span class="label" aria-hidden="true">Status</span>
                <select class="field" aria-label="Status" value={m().status ?? ''} onChange={(e) => update({ status: (e.currentTarget.value || null) as Status | null })}>
                  <option value="">No status</option>
                  <For each={STATUS_ROWS}>{(s) => <option value={s.status}>{s.name}</option>}</For>
                </select>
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
