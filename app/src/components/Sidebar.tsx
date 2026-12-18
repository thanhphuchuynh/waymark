import { createEffect, createSignal, For, type JSX, Show } from 'solid-js'
import { api, type Notebook, type NoteSummary, type Status, type TagDef } from '../api'

export type SideMode = 'notes' | 'status' | 'tags' | 'trash'

export const STATUS_ROWS: { status: Status; name: string; color: string; filled: boolean }[] = [
  { status: 'active', name: 'Active', color: 'var(--accent)', filled: true },
  { status: 'on_hold', name: 'On Hold', color: 'var(--blue)', filled: false },
  { status: 'completed', name: 'Completed', color: 'var(--teal)', filled: true },
  { status: 'dropped', name: 'Dropped', color: '#6b7280', filled: false },
]

export function ago(ms: number): string {
  const m = Math.floor((Date.now() - ms) / 60000)
  if (m < 1) return 'now'
  if (m < 60) return `${m}m`
  if (m < 1440) return `${Math.floor(m / 60)}h`
  if (m < 10080) return new Date(ms).toLocaleDateString(undefined, { weekday: 'short' })
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })
}

const BookIcon = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true" style={{ 'flex-shrink': 0 }}><path d="M4 5a2 2 0 0 1 2-2h12v18H6a2 2 0 0 1-2-2z" /><path d="M8 3v18" /></svg>
)
const Plus = () => <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>

const dotFor = (s: Status | null) => STATUS_ROWS.find((r) => r.status === s)

const loadExpanded = () => new Set<string>(JSON.parse(localStorage.getItem('waymark.expanded') ?? '[]'))

export default function Sidebar(props: {
  mode: SideMode
  notebooks: Notebook[]
  byBook: Map<string | null, NoteSummary[]>
  notes: NoteSummary[]
  trash: NoteSummary[]
  tags: TagDef[]
  activeId?: string
  onOpen: (id: string) => void
  onNewNote: (notebookId: string | null) => void
  onSearch: () => void
  onChanged: () => void
  onTrash: (id: string) => void
  onRestore: (id: string) => void
  onEmptyTrash: () => void
  onNoteDropped: (noteId: string, notebookId: string) => void
}) {
  const [expanded, setExpanded] = createSignal(loadExpanded())
  const [adding, setAdding] = createSignal<string | null | undefined>(undefined) // parent id; null = root
  const [renaming, setRenaming] = createSignal<string>()
  const [deleting, setDeleting] = createSignal<string>()
  const [confirmEmpty, setConfirmEmpty] = createSignal(false)

  const isOpen = (key: string) => expanded().has(key)
  const toggle = (key: string, open?: boolean) => {
    const next = new Set(expanded())
    if (open ?? !next.has(key)) next.add(key)
    else next.delete(key)
    setExpanded(next)
    localStorage.setItem('waymark.expanded', JSON.stringify([...next]))
  }
  // Reveal the active note: expand its notebook chain (or Unfiled) like an editor's file tree.
  createEffect(() => {
    const id = props.activeId
    const note = id && props.notes.find((n) => n.meta.id === id)
    if (!note) return
    const parents = new Map<string, string | null>()
    const walk = (bs: Notebook[], parent: string | null) => bs.forEach((b) => { parents.set(b.id, parent); walk(b.children, b.id) })
    walk(props.notebooks, null)
    let key: string | null = note.meta.notebookId && parents.has(note.meta.notebookId) ? note.meta.notebookId : null
    if (key === null) { if (!isOpen('unfiled')) toggle('unfiled', true); return }
    while (key) { if (!isOpen(key)) toggle(key, true); key = parents.get(key) ?? null }
  })
  const run = (p: Promise<unknown>) => p.then(props.onChanged).catch(props.onChanged)

  const onDrop = (e: DragEvent, target: string | null) => {
    e.preventDefault()
    const book = e.dataTransfer?.getData('waymark/notebook')
    const note = e.dataTransfer?.getData('waymark/note')
    if (book && book !== target) run(api.moveNotebook(book, target))
    if (note && target) props.onNoteDropped(note, target)
  }

  const NameInput = (p: { initial: string; done: (name: string | null) => void }) => {
    let committed = false
    const finish = (v: string | null) => { if (!committed) { committed = true; p.done(v?.trim() || null) } }
    return (
      <input ref={(el) => setTimeout(() => el.focus())} value={p.initial} aria-label="Notebook name" class="field" style={{ width: '100%', height: '26px' }}
        onKeyDown={(e) => { if (e.key === 'Enter') finish(e.currentTarget.value); if (e.key === 'Escape') finish(null) }}
        onBlur={(e) => finish(e.currentTarget.value)} />
    )
  }

  const NoteRow = (p: { n: NoteSummary; depth: number; showTrash?: boolean }) => {
    const d = () => dotFor(p.n.meta.status)
    return (
      <div class="row-wrap" style={{ position: 'relative' }}>
        <button class="row" aria-current={p.n.meta.id === props.activeId} draggable={true}
          onDragStart={(e) => e.dataTransfer?.setData('waymark/note', p.n.meta.id)}
          onClick={() => props.onOpen(p.n.meta.id)} style={{ 'padding-left': `${8 + p.depth * 14 + 17}px` }}>
          <span aria-hidden="true" style={{ width: '7px', height: '7px', 'border-radius': '50%', 'flex-shrink': 0, border: `1.5px solid ${d()?.color ?? 'var(--dim)'}`, background: d()?.filled ? d()!.color : 'transparent' }} />
          <span style={{ flex: 1, overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap', color: p.n.meta.title ? undefined : 'var(--faint)' }}>{p.n.meta.title || 'Untitled'}</span>
          <Show when={p.n.meta.agent}>
            <span role="img" aria-label="Edited by an agent" title="Edited by an agent" style={{ width: '6px', height: '6px', 'border-radius': '50%', background: 'var(--accent)', 'flex-shrink': 0 }} />
          </Show>
          <Show when={p.n.meta.pinned}><span class="label" style={{ color: 'var(--accent)' }}>pin</span></Show>
          <span class="label">{ago(p.n.meta.updatedAt)}</span>
        </button>
        <Show when={p.showTrash !== false}>
          <div class="acts" style={{ position: 'absolute', right: '4px', top: '2px', background: 'var(--bg-hover)', 'border-radius': '6px' }}>
            <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`Move ${p.n.meta.title || 'Untitled'} to Trash`} onClick={() => props.onTrash(p.n.meta.id)}>×</button>
          </div>
        </Show>
      </div>
    )
  }

  const Tree = (p: { books: Notebook[]; depth: number }) => (
    <For each={p.books}>{(b) => (
      <>
        <Show when={renaming() !== b.id} fallback={
          <div style={{ 'padding-left': `${8 + p.depth * 14}px` }}>
            <NameInput initial={b.name} done={(n) => { setRenaming(undefined); if (n) run(api.renameNotebook(b.id, n)) }} />
          </div>}>
          <div class="row-wrap" style={{ position: 'relative' }}
            draggable={true} onDragStart={(e) => e.dataTransfer?.setData('waymark/notebook', b.id)}
            onDragOver={(e) => e.preventDefault()} onDrop={(e) => onDrop(e, b.id)}>
            <button class="row" aria-expanded={isOpen(b.id)} onClick={() => toggle(b.id)} onDblClick={() => setRenaming(b.id)}
              style={{ 'padding-left': `${8 + p.depth * 14}px`, 'font-weight': 500 }}>
              <span aria-hidden="true" style={{ width: '10px', 'font-size': '10px', color: 'var(--faint)' }}>{isOpen(b.id) ? '▾' : '▸'}</span>
              <BookIcon /><span style={{ flex: 1, overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{b.name}</span>
              <span class="label">{props.byBook.get(b.id)?.length || ''}</span>
            </button>
            <div class="acts" style={{ position: 'absolute', right: '4px', top: '2px', background: 'var(--bg-hover)', 'border-radius': '6px' }}>
              <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`New note in ${b.name}`} onClick={() => { toggle(b.id, true); props.onNewNote(b.id) }}><Plus /></button>
              <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`New notebook inside ${b.name}`} onClick={() => { toggle(b.id, true); setAdding(b.id) }}><BookIcon /></button>
              <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`Delete notebook ${b.name}`} onClick={() => setDeleting(b.id)}>×</button>
            </div>
          </div>
        </Show>
        <Show when={deleting() === b.id}>
          <div role="alertdialog" aria-label="Confirm delete" style={{ margin: '4px 8px', padding: '8px', 'border-radius': '6px', background: 'var(--bg-raise)', border: '1px solid var(--line)', 'font-size': '12px', display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
            <span>Delete “{b.name}”? Its notes move to Trash.</span>
            <div style={{ display: 'flex', gap: '6px' }}>
              <button class="field" style={{ color: 'var(--coral)' }} onClick={() => { setDeleting(undefined); run(api.deleteNotebook(b.id)) }}>Delete</button>
              <button class="field" onClick={() => setDeleting(undefined)}>Cancel</button>
            </div>
          </div>
        </Show>
        <Show when={isOpen(b.id)}>
          <Show when={adding() === b.id}>
            <div style={{ 'padding-left': `${8 + (p.depth + 1) * 14}px` }}>
              <NameInput initial="" done={(n) => { setAdding(undefined); if (n) run(api.createNotebook(n, b.id)) }} />
            </div>
          </Show>
          <Tree books={b.children} depth={p.depth + 1} />
          <For each={props.byBook.get(b.id) ?? []}>{(n) => <NoteRow n={n} depth={p.depth + 1} />}</For>
        </Show>
      </>
    )}</For>
  )

  const Group = (p: { key: string; title: JSX.Element; notes: NoteSummary[] }) => (
    <>
      <button class="row" aria-expanded={isOpen(p.key)} onClick={() => toggle(p.key)} style={{ 'font-weight': 500 }}>
        <span aria-hidden="true" style={{ width: '10px', 'font-size': '10px', color: 'var(--faint)' }}>{isOpen(p.key) ? '▾' : '▸'}</span>
        <span style={{ flex: 1, display: 'flex', 'align-items': 'center', gap: '8px' }}>{p.title}</span>
        <span class="label">{p.notes.length}</span>
      </button>
      <Show when={isOpen(p.key)}><For each={p.notes}>{(n) => <NoteRow n={n} depth={0} />}</For></Show>
    </>
  )

  const heading = (title: string, actions?: JSX.Element) => (
    <div style={{ display: 'flex', 'align-items': 'center', padding: '4px 4px 2px 8px' }}>
      <span style={{ flex: 1, 'font-size': '12px', 'font-weight': 500, color: 'var(--muted)' }}>{title}</span>{actions}
    </div>
  )

  return (
    <nav aria-label="Library" class="sidebar" style={{ 'flex-shrink': 0, display: 'flex', 'flex-direction': 'column', gap: '10px', padding: '12px 8px', background: 'var(--bg)', 'border-right': '1px solid var(--line)', 'min-height': 0 }}>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '8px', padding: '0 6px', height: '24px' }}>
        <svg width="18" height="18" viewBox="0 0 100 100" aria-hidden="true"><rect x="2" y="2" width="96" height="96" rx="22" fill="#F2A93B" /><rect x="22" y="64" width="56" height="14" rx="7" fill="#111418" /><rect x="30" y="46" width="40" height="14" rx="7" fill="#111418" /><rect x="39" y="28" width="22" height="14" rx="7" fill="#111418" /></svg>
        <span style={{ 'font-weight': 600 }}>Waymark</span>
      </div>
      <button onClick={props.onSearch} style={{ height: '30px', display: 'flex', 'align-items': 'center', gap: '8px', padding: '0 10px', 'border-radius': '7px', background: 'var(--bg-raise)', border: '1px solid var(--line)', color: 'var(--muted)', 'text-align': 'left' }}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
        <span style={{ flex: 1 }}>Search</span><span style={{ 'font-family': 'var(--mono)', 'font-size': '11px', color: 'var(--faint)' }}>⌘K</span>
      </button>

      <div style={{ flex: 1, 'min-height': 0, overflow: 'auto', display: 'flex', 'flex-direction': 'column', gap: '1px' }}>
        <Show when={props.mode === 'notes'}>
          <div onDragOver={(e) => e.preventDefault()} onDrop={(e) => onDrop(e, null)}>
            {heading('Notebooks', <>
              <button class="icon-btn" aria-label="New notebook" onClick={() => setAdding(null)}><BookIcon /></button>
              <button class="icon-btn" aria-label="New note" onClick={() => props.onNewNote(null)}><Plus /></button>
            </>)}
          </div>
          <Show when={adding() === null}>
            <div style={{ padding: '0 8px' }}><NameInput initial="" done={(n) => { setAdding(undefined); if (n) run(api.createNotebook(n, null)) }} /></div>
          </Show>
          <Tree books={props.notebooks} depth={0} />
          <Show when={props.byBook.get(null)?.length}>
            <Group key="unfiled" title={<>Unfiled</>} notes={props.byBook.get(null) ?? []} />
          </Show>
          <Show when={!props.notebooks.length && !props.notes.length && adding() === undefined}>
            <p style={{ color: 'var(--faint)', padding: '8px', margin: 0, 'font-size': '12px' }}>No notes yet. Create a notebook or press ⌘N.</p>
          </Show>
        </Show>

        <Show when={props.mode === 'status'}>
          {heading('Status')}
          <For each={STATUS_ROWS}>{(s) => (
            <Group key={`status:${s.status}`} notes={props.notes.filter((n) => n.meta.status === s.status)}
              title={<><span aria-hidden="true" style={{ width: '8px', height: '8px', 'border-radius': '50%', border: `2px solid ${s.color}`, background: s.filled ? s.color : 'transparent' }} />{s.name}</>} />
          )}</For>
        </Show>

        <Show when={props.mode === 'tags'}>
          {heading('Tags')}
          <For each={props.tags} fallback={<p style={{ color: 'var(--faint)', padding: '8px', margin: 0, 'font-size': '12px' }}>No tags yet.</p>}>{(t) => (
            <Group key={`tag:${t.name}`} notes={props.notes.filter((n) => n.meta.tags.includes(t.name))}
              title={<><span aria-hidden="true" style={{ width: '7px', height: '7px', 'border-radius': '50%', background: t.color }} />#{t.name}</>} />
          )}</For>
        </Show>

        <Show when={props.mode === 'trash'}>
          {heading('Trash')}
          <For each={props.trash} fallback={<p style={{ color: 'var(--faint)', padding: '8px', margin: 0, 'font-size': '12px' }}>Trash is empty.</p>}>{(n) => (
            <div class="row-wrap" style={{ position: 'relative' }}>
              <NoteRow n={n} depth={-1} showTrash={false} />
              <div class="acts" style={{ position: 'absolute', right: '4px', top: '2px' }}>
                <button class="field" style={{ height: '24px', 'font-size': '11px' }} aria-label={`Restore ${n.meta.title || 'Untitled'}`} onClick={() => props.onRestore(n.meta.id)}>Restore</button>
              </div>
            </div>
          )}</For>
          <Show when={props.trash.length}>
            <div style={{ padding: '8px' }}>
              <Show when={confirmEmpty()} fallback={<button class="field" onClick={() => setConfirmEmpty(true)}>Empty Trash</button>}>
                <div style={{ display: 'flex', gap: '6px', 'align-items': 'center', 'font-size': '12px', 'flex-wrap': 'wrap' }}>
                  <span>Delete {props.trash.length} notes forever?</span>
                  <button class="field" style={{ color: 'var(--coral)' }} onClick={() => { setConfirmEmpty(false); props.onEmptyTrash() }}>Empty</button>
                  <button class="field" onClick={() => setConfirmEmpty(false)}>Cancel</button>
                </div>
              </Show>
            </div>
          </Show>
        </Show>
      </div>
    </nav>
  )
}
