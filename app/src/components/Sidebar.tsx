import { createEffect, createSignal, For, type JSX, Show } from 'solid-js'
import { api, type NoteMeta, type Notebook, type NoteSummary, type Status, type TagDef } from '../api'
import { byDue, dueGroupTitle, dueSections, REMINDER_GROUPS, reminderGroups } from '../lib/reminders'
import { keysOf } from '../lib/shortcuts'
import { splitPersonal } from '../lib/tree'
import { Chips } from './ReminderPanel'

export type SideMode = 'notes' | 'status' | 'tags' | 'trash' | 'reminders'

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

// In Chromium on Windows an arrow or a letter on a closed select picks at once, and these selects act on a pick.
const openList = (e: KeyboardEvent & { currentTarget: HTMLSelectElement }) => {
  if (e.ctrlKey || e.altKey || e.metaKey || !/^(Arrow\w+|Home|End|Page\w+|[^ ])$/.test(e.key)) return
  e.preventDefault()
  e.currentTarget.showPicker?.()
}

const loadExpanded = () => new Set<string>(JSON.parse(localStorage.getItem('waymark.expanded') ?? '[]'))

export default function Sidebar(props: {
  mode: SideMode
  notebooks: Notebook[]
  byBook: Map<string | null, NoteSummary[]>
  notes: NoteSummary[]
  trash: NoteSummary[]
  tags: TagDef[]
  agentsSeePersonal?: boolean
  activeId?: string
  onOpen: (id: string) => void
  onNewNote: (notebookId: string | null) => void
  onSearch: () => void
  onChanged: () => void
  onTrash: (id: string) => void
  onRestore: (id: string) => void
  onEmptyTrash: () => void
  onNoteDropped: (noteId: string, notebookId: string) => void
  /** A note's meta changed by a row button. */
  onMeta: (m: NoteMeta) => void
  onRemind: (m: NoteMeta) => void
  onError: (e: unknown) => void
  /** By title. `notes` and `byBook` hold none of them. */
  templates: NoteSummary[]
  /** The daily note template's id, as chosen, also when it is no longer a template. */
  dailyTemplate: string | null
  onDailyTemplate: (id: string | null) => void
  onNewFrom: (id: string) => void
  onNewTemplate: () => void
  onToday: () => void
}) {
  const [expanded, setExpanded] = createSignal(loadExpanded())
  const [adding, setAdding] = createSignal<string | null | undefined>(undefined) // parent id; null = root
  const [renaming, setRenaming] = createSignal<string>()
  const [deleting, setDeleting] = createSignal<string>()
  const [confirmEmpty, setConfirmEmpty] = createSignal(false)
  const [sort, setSort] = createSignal(localStorage.getItem('waymark.sort') ?? 'edited')
  const [groupDue, setGroupDue] = createSignal(localStorage.getItem('waymark.groupDue') === '1')
  const sorted = (notes: NoteSummary[]) => (sort() === 'due' ? [...notes].sort(byDue) : notes)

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
    if (props.templates.some((n) => n.meta.id === id)) { if (!isOpen('templates')) toggle('templates', true); return }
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

  const sections = () => splitPersonal(props.notebooks)
  /** A notebook dropped on a section's heading moves to that section's top level. */
  const onSectionDrop = (e: DragEvent, personal: boolean) => {
    e.preventDefault()
    const book = e.dataTransfer?.getData('waymark/notebook')
    if (book) run(api.setNotebookPersonal(book, personal))
  }
  const createPersonal = (name: string) => run(api.createNotebook(name, null).then((id) => api.setNotebookPersonal(id, true)))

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

  // Notes and templates in a notebook and those inside it: all go to Trash with it.
  const inside = (b: Notebook): number =>
    (props.byBook.get(b.id)?.length ?? 0) + props.templates.filter((n) => n.meta.notebookId === b.id).length + b.children.reduce((sum, c) => sum + inside(c), 0)

  const bookName = (id: string | null, books = props.notebooks): string | undefined => {
    for (const b of books) {
      const name = b.id === id ? b.name : bookName(id, b.children)
      if (name) return name
    }
  }
  const hasChips = (n: NoteSummary) => !!(n.meta.due || n.reminder || (n.meta.trashed && n.meta.reminder))
  const act = (p: Promise<NoteMeta>) => run(p.then(props.onMeta, props.onError))
  const snooze = (id: string, choice: string) => {
    const now = new Date()
    const until = choice === 'tomorrow'
      ? new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9).getTime()
      : now.getTime() + Number(choice) * 60_000
    act(api.snoozeReminder(id, until))
  }

  const ReminderRow = (p: { n: NoteSummary }) => {
    const title = () => p.n.meta.title || 'Untitled'
    const small = { height: '22px', 'font-size': '11px' }
    return (
      <div style={{ display: 'flex', 'flex-direction': 'column', gap: '4px', 'padding-bottom': '6px' }}>
        <button class="row" aria-current={p.n.meta.id === props.activeId} onClick={() => props.onOpen(p.n.meta.id)}
          style={{ height: 'auto', padding: '4px 8px', 'flex-direction': 'column', 'align-items': 'flex-start', gap: '3px' }}>
          <span style={{ width: '100%', overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{title()}</span>
          <span style={{ display: 'flex', 'flex-wrap': 'wrap', gap: '4px', 'font-size': '11px' }}><Chips note={p.n} /></span>
          <span class="label">{bookName(p.n.meta.notebookId) ?? 'Unfiled'}</span>
        </button>
        <div style={{ display: 'flex', 'flex-wrap': 'wrap', gap: '4px', padding: '0 8px' }}>
          <button class="field" style={small} aria-label={`Done: ${title()}`} onClick={() => act(api.markReminderDone(p.n.meta.id, p.n.reminder!.dueKey ?? p.n.reminder!.nextKey!))}>Done</button>
          <select class="field" style={small} aria-label={`Snooze ${title()}`} onKeyDown={openList} onChange={(e) => { const c = e.currentTarget.value; e.currentTarget.value = ''; if (c) snooze(p.n.meta.id, c) }}>
            <option value="">Snooze ▾</option>
            <option value="10">10 Minutes</option>
            <option value="60">1 Hour</option>
            <option value="tomorrow">Tomorrow 09:00</option>
          </select>
          <button class="field" style={small} aria-label={`Edit reminder for ${title()}`} onClick={() => props.onRemind(p.n.meta)}>Edit</button>
          <button class="field" style={small} aria-label={`Remove reminder for ${title()}`} onClick={() => act(api.clearReminder(p.n.meta.id))}>Remove</button>
        </div>
      </div>
    )
  }

  const NoteRow = (p: { n: NoteSummary; depth: number; showTrash?: boolean }) => {
    const d = () => dotFor(p.n.meta.status)
    return (
      <div class="row-wrap" style={{ position: 'relative' }}>
        <button class="row" aria-current={p.n.meta.id === props.activeId} draggable={true}
          onDragStart={(e) => e.dataTransfer?.setData('waymark/note', p.n.meta.id)}
          onClick={() => props.onOpen(p.n.meta.id)} style={{ 'padding-left': `${8 + p.depth * 14 + 17}px`, ...(hasChips(p.n) && { height: 'auto', 'min-height': '28px', 'flex-wrap': 'wrap', 'padding-top': '4px', 'padding-bottom': '4px' }) }}>
          <span aria-hidden="true" style={{ width: '7px', height: '7px', 'border-radius': '50%', 'flex-shrink': 0, border: `1.5px solid ${d()?.color ?? 'var(--dim)'}`, background: d()?.filled ? d()!.color : 'transparent' }} />
          <span style={{ flex: 1, overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap', color: p.n.meta.title ? undefined : 'var(--faint)' }}>{p.n.meta.title || 'Untitled'}</span>
          <Show when={p.n.meta.agent}>
            <span role="img" aria-label="Edited by an agent" title="Edited by an agent" style={{ width: '6px', height: '6px', 'border-radius': '50%', background: 'var(--accent)', 'flex-shrink': 0 }} />
          </Show>
          <Show when={p.n.meta.pinned}><span class="label" style={{ color: 'var(--accent)' }}>pin</span></Show>
          <span class="label">{ago(p.n.meta.updatedAt)}</span>
          <Show when={hasChips(p.n)}>
            <span style={{ 'flex-basis': '100%', display: 'flex', 'flex-wrap': 'wrap', gap: '4px', 'font-size': '11px' }}><Chips note={p.n} /></span>
          </Show>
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
              <Show when={p.depth === 0}>
                <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`Move ${b.name} to ${b.personal ? 'Notebooks' : 'Personal'}`}
                  title={b.personal ? 'Move to Notebooks' : 'Move to Personal'} onClick={() => run(api.setNotebookPersonal(b.id, !b.personal))}>⇅</button>
              </Show>
              <button class="icon-btn" style={{ width: '24px', height: '24px' }} aria-label={`Delete notebook ${b.name}`} onClick={() => setDeleting(b.id)}>×</button>
            </div>
          </div>
        </Show>
        <Show when={deleting() === b.id}>
          <div role="alertdialog" aria-label="Confirm delete" style={{ margin: '4px 8px', padding: '8px', 'border-radius': '6px', background: 'var(--bg-raise)', border: '1px solid var(--line)', 'font-size': '12px', display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
            <span>Delete “{b.name}”? {inside(b) === 1 ? 'Its 1 note moves to Trash.' : `Its ${inside(b)} notes move to Trash, including those in notebooks inside it.`}</span>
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
          <For each={sorted(props.byBook.get(b.id) ?? [])}>{(n) => <NoteRow n={n} depth={p.depth + 1} />}</For>
        </Show>
      </>
    )}</For>
  )

  const Group = (p: { key: string; title: JSX.Element; notes: NoteSummary[]; byDue?: boolean }) => (
    <>
      <button class="row" aria-expanded={isOpen(p.key)} onClick={() => toggle(p.key)} style={{ 'font-weight': 500 }}>
        <span aria-hidden="true" style={{ width: '10px', 'font-size': '10px', color: 'var(--faint)' }}>{isOpen(p.key) ? '▾' : '▸'}</span>
        <span style={{ flex: 1, display: 'flex', 'align-items': 'center', gap: '8px' }}>{p.title}</span>
        <span class="label">{p.notes.length}</span>
      </button>
      <Show when={isOpen(p.key)}>
        <Show when={p.byDue} fallback={<For each={sorted(p.notes)}>{(n) => <NoteRow n={n} depth={0} />}</For>}>
          <For each={dueSections([...p.notes].sort(byDue))}>{([bucket, notes]) => (
            <>
              <span class="label" style={{ padding: '4px 8px 0 25px' }}>{dueGroupTitle(bucket)}</span>
              <For each={notes}>{(n) => <NoteRow n={n} depth={0} />}</For>
            </>
          )}</For>
        </Show>
      </Show>
    </>
  )

  let templateRow: HTMLButtonElement | undefined
  const pickNew = (value: string) => {
    if (value === 'blank') props.onNewNote(null)
    else if (value === 'today') props.onToday()
    else if (value === 'manage') { toggle('templates', true); templateRow?.focus() }
    else if (value) props.onNewFrom(value.slice('from:'.length))
  }
  const newMenu = () => (
    <span style={{ position: 'relative', display: 'inline-flex' }}>
    <select class="icon-btn new-menu" aria-label="New note, or from a template" title={`New note, or from a template (Today's Note: ${keysOf('today')})`}
      onKeyDown={openList} onChange={(e) => { const v = e.currentTarget.value; e.currentTarget.value = ''; pickNew(v) }}>
      <option value="">Choose…</option>
      <option value="blank">Blank Note</option>
      <Show when={props.templates.length}>
        <optgroup label="From template">
          <For each={props.templates}>{(n) => <option value={`from:${n.meta.id}`}>{n.meta.title || 'Untitled'}</option>}</For>
        </optgroup>
      </Show>
      <option value="today">Today's Note</option>
      <option value="manage">Manage Templates…</option>
    </select>
    {/* The closed control shows only this: its first option is there to be read out. */}
    <span aria-hidden="true" style={{ position: 'absolute', inset: 0, display: 'flex', 'align-items': 'center', 'justify-content': 'center', 'font-size': '11px', color: 'var(--muted)', 'pointer-events': 'none' }}>▾</span>
    </span>
  )
  const missing = () => !!props.dailyTemplate && !props.templates.some((n) => n.meta.id === props.dailyTemplate)
  const Templates = () => (
    <>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '2px', 'margin-top': '8px' }}>
        <button ref={templateRow} class="row" aria-expanded={isOpen('templates')} onClick={() => toggle('templates')} style={{ flex: 1, 'font-weight': 500 }}>
          <span aria-hidden="true" style={{ width: '10px', 'font-size': '10px', color: 'var(--faint)' }}>{isOpen('templates') ? '▾' : '▸'}</span>
          <span style={{ flex: 1 }}>Templates</span>
          <span class="label">{props.templates.length || ''}</span>
        </button>
        <button class="icon-btn" aria-label="New Template" title="New Template" onClick={() => { toggle('templates', true); props.onNewTemplate() }}><Plus /></button>
      </div>
      <Show when={isOpen('templates')}>
        <For each={props.templates} fallback={<div style={{ color: 'var(--faint)', padding: '4px 8px', 'font-size': '12px' }}>
          <div style={{ color: 'var(--muted)' }}>No templates</div>Make any note a template with Make Template in its Info panel
        </div>}>
          {(n) => <NoteRow n={n} depth={0} />}
        </For>
        <label style={{ display: 'flex', 'flex-direction': 'column', gap: '4px', padding: '6px 8px' }}>
          <span class="label">Daily note template</span>
          {/* Set again after the options change: one that comes while "missing" is selected loses to it. */}
          <select ref={(el) => createEffect(() => { props.templates.length; el.value = props.dailyTemplate ?? '' })}
            class="field" style={{ height: '24px', 'font-size': '12px' }} onChange={(e) => props.onDailyTemplate(e.currentTarget.value || null)}>
            <option value="" selected={!props.dailyTemplate}>Blank</option>
            <For each={props.templates}>{(n) => <option value={n.meta.id} selected={n.meta.id === props.dailyTemplate}>{n.meta.title || 'Untitled'}</option>}</For>
            <Show when={missing()}><option value={props.dailyTemplate!} selected>Blank (template missing)</option></Show>
          </select>
        </label>
      </Show>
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
        <span style={{ flex: 1 }}>Search</span><span style={{ 'font-family': 'var(--mono)', 'font-size': '11px', color: 'var(--faint)' }}>{keysOf('palette')}</span>
      </button>

      <Show when={props.mode === 'notes' || props.mode === 'status' || props.mode === 'tags'}>
        <label style={{ display: 'flex', 'align-items': 'center', 'justify-content': 'flex-end', gap: '6px', padding: '0 6px' }}>
          <span class="label">Sort</span>
          <select class="field" style={{ height: '22px', 'font-size': '11px' }} value={sort()} onChange={(e) => { setSort(e.currentTarget.value); localStorage.setItem('waymark.sort', e.currentTarget.value) }}>
            <option value="edited">Last Edited</option>
            <option value="due">Due Date</option>
          </select>
        </label>
      </Show>

      <div style={{ flex: 1, 'min-height': 0, overflow: 'auto', display: 'flex', 'flex-direction': 'column', gap: '1px' }}>
        <Show when={props.mode === 'notes'}>
          <div onDragOver={(e) => e.preventDefault()} onDrop={(e) => onSectionDrop(e, true)}>
            {heading('Personal', <button class="icon-btn" aria-label="New Personal notebook" onClick={() => setAdding('personal')}><BookIcon /></button>)}
            <p class="label" style={{ margin: 0, padding: '0 8px 2px' }}>Agents {props.agentsSeePersonal ? 'can' : "can't"} see Personal</p>
          </div>
          <Show when={adding() === 'personal'}>
            <div style={{ padding: '0 8px' }}><NameInput initial="" done={(n) => { setAdding(undefined); if (n) createPersonal(n) }} /></div>
          </Show>
          <Tree books={sections().personal} depth={0} />
          <div onDragOver={(e) => e.preventDefault()} onDrop={(e) => onSectionDrop(e, false)}>
            {heading('Notebooks', <>
              <button class="icon-btn" aria-label="New notebook" onClick={() => setAdding(null)}><BookIcon /></button>
              <button class="icon-btn" aria-label="New note" onClick={() => props.onNewNote(null)}><Plus /></button>
              {newMenu()}
            </>)}
          </div>
          <Show when={adding() === null}>
            <div style={{ padding: '0 8px' }}><NameInput initial="" done={(n) => { setAdding(undefined); if (n) run(api.createNotebook(n, null)) }} /></div>
          </Show>
          <Tree books={sections().work} depth={0} />
          <Show when={props.byBook.get(null)?.length}>
            <Group key="unfiled" title={<>Unfiled</>} notes={props.byBook.get(null) ?? []} />
          </Show>
          <Templates />
          <Show when={!props.notebooks.length && !props.notes.length && adding() === undefined}>
            <p style={{ color: 'var(--faint)', padding: '8px', margin: 0, 'font-size': '12px' }}>No notes yet. Create a notebook or press {keysOf('newNote')}.</p>
          </Show>
        </Show>

        <Show when={props.mode === 'status'}>
          {heading('Status')}
          <label style={{ display: 'flex', 'align-items': 'center', gap: '6px', padding: '2px 8px', 'font-size': '12px', color: 'var(--muted)' }}>
            <input type="checkbox" checked={groupDue()} onChange={(e) => { setGroupDue(e.currentTarget.checked); localStorage.setItem('waymark.groupDue', e.currentTarget.checked ? '1' : '0') }} />
            Group by Due Date
          </label>
          <For each={STATUS_ROWS}>{(s) => (
            <Group key={`status:${s.status}`} byDue={groupDue()} notes={props.notes.filter((n) => n.meta.status === s.status)}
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

        <Show when={props.mode === 'reminders'}>
          {heading('Reminders')}
          <For each={reminderGroups(props.notes)} fallback={<p style={{ color: 'var(--faint)', padding: '8px', margin: 0, 'font-size': '12px' }}>No reminders.</p>}>{([bucket, notes]) => (
            <>
              <span class="label" style={{ padding: '8px 8px 2px', color: bucket === 'overdue' ? 'var(--coral)' : undefined }}>{REMINDER_GROUPS[bucket]}</span>
              <For each={notes}>{(n) => <ReminderRow n={n} />}</For>
            </>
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
