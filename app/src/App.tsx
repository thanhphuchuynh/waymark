import { batch, createComputed, createEffect, createMemo, createResource, createSignal, For, Index, type JSX, on, onCleanup, onMount, Show, untrack } from 'solid-js'
import { api, isGone, isSignedOut, serverLine, type Notebook, type NoteMeta, type NoteSummary, type OpenedNote } from './api'
import EditorPane, { type Cursor, PANE_EVENT, RELOAD_EVENT } from './components/EditorPane'
import InfoPanel, { DUE_EVENT } from './components/InfoPanel'
import ReminderPanel from './components/ReminderPanel'
import Palette from './components/Palette'
import SettingsPanel, { type Section } from './components/SettingsPanel'
import { stopImport } from './components/ImportSection'
import ShortcutsPanel from './components/ShortcutsPanel'
import LockedNote from './components/LockedNote'
import RenameBar from './components/RenameBar'
import LinksSection from './components/LinksSection'
import HistoryDialog from './components/HistoryDialog'
import Resizer from './components/Resizer'
import { Vim } from '@replit/codemirror-vim'
import { listen } from '@tauri-apps/api/event'
import Sidebar, { type SideMode } from './components/Sidebar'
import { fitLayout, PANE_MIN, PANEL_MIN, type Panel } from './lib/layout'
import { reminderGroups } from './lib/reminders'
import { createRename, renameLine } from './lib/rename'
import { saves } from './lib/saves'
import { DEFAULTS, dismissNotice, type Layout, settings, settingsNotice, updateSettings } from './lib/settings'
import { keysOf, matchShortcut, SHORTCUTS, type ShortcutId } from './lib/shortcuts'
import { splitTemplates } from './lib/templates'
import { groupByNotebook } from './lib/tree'
import { clearDrawings } from './lib/diagrams'
import type { TableAction } from './lib/tables'
import type { VimCommand } from './lib/vimCommands'

const TABLE_COMMANDS: [string, TableAction][] = [
  ['Insert Table', 'insertTable'], ['Add Table Row Above', 'rowAbove'], ['Add Table Row Below', 'rowBelow'],
  ['Add Table Column Left', 'columnLeft'], ['Add Table Column Right', 'columnRight'], ['Align Table Column Left', 'alignLeft'],
  ['Align Table Column Center', 'alignCenter'], ['Align Table Column Right', 'alignRight'], ['Delete Table Row', 'deleteRow'],
  ['Delete Table Column', 'deleteColumn'], ['Line Up Columns', 'lineUp'],
]

type PaneId = 'p1' | 'p2'
type Pane = { id: PaneId; tabs: string[]; active?: string }

const flattenBooks = (books: Notebook[], prefix: string[] = [], out: { id: string; label: string; path: string[] }[] = []) => {
  for (const b of books) {
    const path = [...prefix, b.name]
    out.push({ id: b.id, label: path.join(' / '), path })
    flattenBooks(b.children, path, out)
  }
  return out
}

const RailButton = (p: { label: string; on?: boolean; onClick: () => void; children: JSX.Element }) => (
  <button aria-label={p.label} title={p.label} aria-pressed={p.on ?? false} onClick={p.onClick}
    style={{ width: '32px', height: '32px', display: 'flex', 'align-items': 'center', 'justify-content': 'center', 'border-radius': '7px', background: p.on ? 'var(--bg-hover)' : 'none', color: p.on ? 'var(--text-strong)' : 'var(--muted)' }}>
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">{p.children}</svg>
  </button>
)

export default function App() {
  const [mode, setMode] = createSignal<SideMode>('notes')
  const [panes, setPanes] = createSignal<Pane[]>([{ id: 'p1', tabs: [] }])
  const [focused, setFocusedPane] = createSignal<PaneId>('p1')
  const setFocused = (id: PaneId) => {
    if (id !== focused()) leave('.info-panel') // before it shows the other pane's note
    setFocusedPane(id)
  }
  const [palette, setPalette] = createSignal(false)
  const [error, setError] = createSignal('')
  const [metas, setMetas] = createSignal<Record<string, NoteMeta>>({})
  const [bodies, setBodies] = createSignal<Record<string, string>>({})
  const [cursor, setCursor] = createSignal<Cursor>()
  const [vimMode, setVimMode] = createSignal<string | null>(null)
  // The section Settings was opened at.
  const [settingsAt, setSettingsAt] = createSignal<Section>()
  const [shortcutsOpen, setShortcutsOpen] = createSignal(false)
  const [reminding, setReminding] = createSignal<NoteMeta>()
  // The note whose Version History is open.
  const [historyOf, setHistoryOf] = createSignal<string>()
  const dialogOpen = createMemo(() => !!(settingsAt() || shortcutsOpen() || reminding() || historyOf()))
  // Goes up when another note may have changed, so backlinks and mentions are asked for again.
  const [revision, setRevision] = createSignal(0)
  const bump = () => setRevision((r) => r + 1)
  let bumpTimer: number | undefined
  onCleanup(() => clearTimeout(bumpTimer))
  // Locked notes no held key opens: their panes show the placeholder, and their text leaves the webview.
  const [away, setAway] = createSignal<ReadonlySet<string>>(new Set())
  const [agentsSee, { refetch: refetchAgents }] = createResource(() => api.agentsSeePersonal().catch(() => false))
  const [sync, { refetch: refetchSync }] = createResource(() => api.syncStatus().catch(() => null))

  // ponytail: loads every live note's summary and groups client-side; add a per-notebook query if 10k-note refreshes get slow.
  const [notes, { refetch: refetchNotes, mutate: setNotes }] = createResource(() => api.listNotes({ trashed: false }), { initialValue: [] })
  const [trash, { refetch: refetchTrash }] = createResource(() => api.listNotes({ trashed: true }), { initialValue: [] })
  const [notebooks, { refetch: refetchBooks }] = createResource(() => api.notebooks(), { initialValue: [] })
  const [tags, { refetch: refetchTags }] = createResource(() => api.tags(), { initialValue: [] })

  // Lists and counts use `listed`; titles, tabs and the open pane use all notes.
  const listed = createMemo(() => splitTemplates(notes()))
  const [dailyTemplate, { refetch: refetchDaily, mutate: setDaily }] = createResource(() => api.dailyTemplate().catch(() => null))
  const locked = createMemo(() => new Set(notes().filter((n) => n.meta.locked).map((n) => n.meta.id)))
  const byBook = createMemo(() => groupByNotebook(listed().notes, notebooks()))
  const books = createMemo(() => flattenBooks(notebooks()))
  const fail = (e: unknown) => setError(String(e))
  /** For the open note: one that was deleted for good closes by itself (`dropGone`), with nothing said. */
  const failOpen = (e: unknown) => { if (!isGone(e)) fail(e) }
  /** One dialog at a time: Lock Note asks for Settings only once it has an answer. */
  const openSettings = (section: Section = 'general') => {
    if (dialogOpen()) return
    setPalette(false)
    setSettingsAt(section)
  }
  // The lists are drawn again: a row that had the keyboard is gone then.
  const closeSettings = () => { setSettingsAt(undefined); refetchSync(); refetchAgents(); refreshLock(); refreshAll().then(keepKeyboard) }
  const toggleVim = () => updateSettings({ editor: { vim: !settings().editor.vim } })
  const refreshAll = () => { bump(); return Promise.all([refetchNotes(), refetchTrash(), refetchBooks(), refetchTags()]) }

  /** What still holds a locked note's text once its panes are gone: Vim's registers, which every editor shares, the
   * pictures of diagrams and formulas, and the editor or preview that a dialog would give the keyboard back to. */
  const forgetText = () => { Vim.resetVimGlobalState_(); clearDrawings(); place = null }
  const refreshLock = () => api.lockedAway().then((ids) => {
    if (ids.some((id) => !away().has(id))) forgetText()
    saves.forget(ids)
    // Its history closes, and stays closed after an unlock.
    if (ids.includes(historyOf()!)) setHistoryOf(undefined)
    setAway((old) => (old.size === ids.length && ids.every((id) => old.has(id)) ? old : new Set(ids)))
    if (ids.some((id) => id in bodies())) setBodies((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !ids.includes(id))))
    dropGone()
  }, fail)
  refreshLock()
  const afterLockChange = () => { refreshLock(); refetchNotes(); refetchTrash(); bump() }
  const lockNow = () => saves.lockNow().catch(fail).finally(afterLockChange)
  const toggleLock = async (m: NoteMeta) => {
    try {
      await saves.flush(m.id)
      if (!m.locked) {
        const s = await api.lockStatus()
        if (!s.set_up || !s.unlocked) return openSettings()
      }
      onSaved(await (m.locked ? api.removeLock(m.id) : api.lockNote(m.id)))
      afterLockChange()
      window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id: m.id } }))
    } catch (e) { fail(e) }
  }
  // Reading a locked note counts as using it, so the idle lock waits.
  let touched = 0
  const touch = (id?: string) => {
    if (!id || !metas()[id]?.locked || away().has(id) || Date.now() - touched < 10_000) return
    touched = Date.now()
    api.touchUnlocked().catch(() => {})
  }

  const pane = (id: PaneId) => panes().find((p) => p.id === id)
  const activeId = () => pane(focused())?.active
  const summaryOf = (id?: string) => notes().find((n) => n.meta.id === id) ?? trash().find((n) => n.meta.id === id)
  // Overdue plus today's, red when anything is overdue.
  const badge = createMemo(() => {
    const due = reminderGroups(listed().notes).filter(([b]) => b !== 'upcoming')
    return { count: due.reduce((sum, [, n]) => sum + n.length, 0), overdue: due.some(([b]) => b === 'overdue') }
  })
  /** Reminders and due dates are for ordinary notes. */
  const canRemind = (m?: NoteMeta): m is NoteMeta => !!m && !m.trashed && !m.template
  const remind = (m?: NoteMeta) => { if (canRemind(m)) setReminding(m) }
  const titleOf = (id: string) => metas()[id]?.title ?? notes().find((n) => n.meta.id === id)?.meta.title ?? ''
  const pathOf = (id: string) => {
    const m = metas()[id]
    const book = books().find((b) => b.id === m?.notebookId)
    return [...(book?.path ?? ['Unfiled']), titleOf(id) || 'Untitled'].join(' / ')
  }

  // The open note, if its text may be shown.
  const readable = () => {
    const m = metas()[activeId() ?? '']
    return m && !away().has(m.id) ? m : undefined
  }
  const historyNote = () => (readable()?.trashed ? undefined : readable())
  // Changes when the note does, whether it was saved here or arrived from elsewhere.
  const changedAt = (id: string) => Math.max(metas()[id]?.updatedAt ?? 0, summaryOf(id)?.meta.updatedAt ?? 0)

  const updatePane = (id: PaneId, f: (p: Pane) => Pane) => setPanes((ps) => ps.map((p) => (p.id === id ? f(p) : p)))
  // The title `:e` found no note for, until the next note opens.
  const [missing, setMissing] = createSignal('')
  // Goes up when the person opens a note or a list: an answer still on its way then stays shut.
  let ticket = 0
  const goTo = (m: SideMode) => { ticket++; setMode(m); showPanel('sidebar') }
  // Where the next pane to load this note puts the cursor. Without one it only takes the keyboard.
  let start: { id: string; cursor?: number | null; title: boolean } | undefined
  const takeStart = (id: string) => {
    if (start?.id !== id) return
    const s = start
    start = undefined
    return dialogOpen() || palette() ? { ...s, quiet: true } : s // what is typed there next must not go into the note
  }
  const open = (noteId: string, where: PaneId = focused()) => {
    ticket++
    setMissing('')
    if (start?.id !== noteId) start = undefined
    if (pane(where)?.active !== noteId) leave('.info-panel') // its fields are about the note open until now
    updatePane(where, (p) => ({ ...p, tabs: p.tabs.includes(noteId) ? p.tabs : [...p.tabs, noteId], active: noteId }))
    setFocused(where)
  }
  const closeTab = (where: PaneId, noteId: string) => {
    const p = pane(where)
    if (!p) return
    if (where === focused() && p.active === noteId) leave('.info-panel') // as in `open`
    const i = p.tabs.indexOf(noteId)
    const tabs = p.tabs.filter((t) => t !== noteId)
    const active = p.active === noteId ? tabs[Math.min(i, tabs.length - 1)] : p.active
    if (where === 'p2' && !tabs.length) { setPanes((ps) => ps.filter((x) => x.id !== 'p2')); setFocused('p1'); return }
    updatePane(where, () => ({ id: where, tabs, active }))
  }
  const closeEverywhere = (noteId: string) => panes().forEach((p) => { if (p.tabs.includes(noteId)) closeTab(p.id, noteId) })
  // A note deleted for good elsewhere is in neither list: nothing of it stays, so nothing outlives
  // a lock. The core is asked too, as a new note isn't in the lists at once.
  const dropGone = () => new Set([...panes().flatMap((p) => p.tabs), ...Object.keys(bodies())]).forEach((id) => {
    if (summaryOf(id)) return
    api.note(id).catch((e) => {
      if (!isGone(e)) return
      if (metas()[id]?.locked) forgetText()
      rename.gone(id)
      // Before its tabs: a dialog that closes gives the keyboard back, and what is typed must not go into the next note.
      if (historyOf() === id) setHistoryOf(undefined)
      // The reminder can be that of a note behind the open one, which would get the keyboard.
      if (reminding()?.id === id) { setReminding(undefined); letGo() }
      saves.forget([id])
      closeEverywhere(id)
      setBodies((all) => Object.fromEntries(Object.entries(all).filter(([other]) => other !== id)))
    })
  })
  // Notes that land in Trash (directly or with their notebook) lose their tabs. One opened from there
  // stays, until it is deleted for good.
  createEffect(on(trash, (t, before) => {
    const old = new Set(before?.map((n) => n.meta.id))
    t.forEach((n) => { if (!old.has(n.meta.id)) closeEverywhere(n.meta.id) })
  }, { defer: true }))
  // Either list can be the last to say that a note is gone.
  createEffect(on([notes, trash], () => dropGone(), { defer: true }))
  const tellPane = (detail: 'preview' | 'focus') => window.dispatchEvent(new CustomEvent(PANE_EVENT, { detail }))
  // Before another note is the open one: a half-typed tag belongs to the old one, and typing must not go on there.
  const letGo = () => (document.activeElement as HTMLElement | null)?.blur()
  /** What is half typed in this side panel is kept, as when clicking elsewhere. */
  const leave = (panel: '.sidebar' | '.info-panel') => { if (document.activeElement?.closest(panel)) letGo() }
  // How many notes are being made: the next one gets the keyboard, and until then no other does.
  let making = 0
  /** Nobody has the keyboard, and it isn't kept for the palette, a dialog or a note being made. */
  const free = () => document.activeElement === document.body && !palette() && !dialogOpen() && !making
  /** With the keyboard on nobody, the open note gets it. One with a `start` takes it itself, once it has loaded. */
  const keepKeyboard = () => { if (free() && start?.id !== activeId()) tellPane('focus') }
  // The person's place before a dialog or the palette opened: what had the keyboard.
  let place: Element | null = null
  createComputed(on([dialogOpen, palette], (open) => { if (open.includes(true)) place = document.activeElement }))
  const goBack = () => {
    // The text goes through its editor, which knows the caret.
    if (free() && place instanceof HTMLElement && !place.matches('.cm-content')) place.focus({ preventScroll: true })
    keepKeyboard() // that place is gone, or was the text
    place = null
  }
  createEffect(on(dialogOpen, (open) => { if (!open) goBack() }, { defer: true }))
  /** Gives the keyboard back first: what was chosen then does what its key does. */
  const closePalette = (run?: () => unknown) => { setPalette(false); goBack(); run?.() }
  const focusPane = (id: PaneId) => {
    if (!pane(id)) return
    letGo()
    setFocused(id)
    tellPane('focus')
  }
  /** Opens a note and puts the keyboard in it, once it has loaded: a letter typed before that would be an edit to an empty text. */
  const enter = (noteId: string, where: PaneId = focused()) => {
    if (pane(where)?.active === noteId) return focusPane(where)
    letGo()
    start = { id: noteId, title: false }
    open(noteId, where)
  }
  /** Opens a note that nobody waits for: it gets the keyboard only if nothing else has it. */
  const show = (noteId: string) => {
    if (activeId() === noteId) return keepKeyboard()
    start = { id: noteId, title: false }
    open(noteId)
  }
  const split = () => {
    const current = activeId()
    if (!pane('p2')) setPanes((ps) => [...ps, { id: 'p2', tabs: [] }])
    if (current) enter(current, 'p2')
    else setFocused('p2')
  }
  /** One pane again. It gets the right one's tabs too, and shows the note that had the focus. */
  const unsplit = () => {
    const [left, right] = panes()
    const stays = focused() === 'p1' && left.active
    const next = right.active ?? left.active
    if (!stays) letGo()
    setPanes([{ ...left, tabs: [...new Set([...left.tabs, ...right.tabs])] }])
    setFocused('p1')
    if (!stays && next) enter(next)
    else keepKeyboard()
  }
  const stepTab = (by: 1 | -1) => {
    const p = pane(focused())
    if (p?.active && p.tabs.length > 1) enter(p.tabs[(p.tabs.indexOf(p.active) + by + p.tabs.length) % p.tabs.length])
  }
  /** Closes the open tab. The keyboard goes to the next one, or to the other pane after the last. */
  const closeActive = () => {
    const where = focused()
    const other = where === 'p1' ? 'p2' : 'p1'
    if (!activeId()) return
    letGo()
    closeTab(where, activeId()!)
    const next = pane(where)?.active
    if (next) start = { id: next, title: false }
    else if (pane(other)?.active) focusPane(other)
  }

  // The side panels and the panes: what is saved, with the border being dragged laid over it, as far as it fits.
  const [width, setWidth] = createSignal(window.innerWidth)
  const [askedPanel, setAskedPanel] = createSignal<Panel>()
  const [draft, setDraft] = createSignal<Partial<Layout>>({})
  // Out for lack of room when the other panel was hidden: who hides one wants the room, not the other. Not saved.
  const [keptOut, setKeptOut] = createSignal<Panel>()
  const paneCount = createMemo(() => panes().length as 1 | 2)
  const fit = createMemo(() => fitLayout(width(), { ...settings().layout, ...draft(), ...(keptOut() && { [`${keptOut()}Hidden`]: true }) }, paneCount(), askedPanel()))
  createComputed(on([width, paneCount], () => setKeptOut(), { defer: true }))
  const onResize = () => setWidth(window.innerWidth)
  window.addEventListener('resize', onResize)
  onCleanup(() => window.removeEventListener('resize', onResize))
  /** Only the border that moved is saved: a small window shrinks the others too. */
  const saveLayout = (layout: Partial<Layout>) => batch(() => { setDraft({}); updateSettings({ layout }) })
  // From the draft: a panel hidden in the middle of a drag has no width on screen.
  const commit = () => saveLayout(draft())
  const showPanel = (panel: Panel) => {
    if (fit()[panel] !== null) return
    const hidden = `${panel}Hidden` as const
    batch(() => {
      setAskedPanel(panel)
      setKeptOut()
      if (settings().layout[hidden]) updateSettings({ layout: { [hidden]: false } })
    })
  }
  // By what is on screen: a panel that is only out of room comes, too.
  const togglePanel = (panel: Panel) => {
    if (fit()[panel] === null) return showPanel(panel)
    const other = panel === 'info' ? 'sidebar' : 'info'
    batch(() => {
      if (fit()[other] === null) setKeptOut(other)
      updateSettings({ layout: { [`${panel}Hidden`]: true } })
    })
  }
  // A hidden panel leaves the page: what is half typed there is kept first, and the note gets the keyboard after.
  const sidebarOn = createMemo(() => fit().sidebar !== null)
  const infoOn = createMemo(() => fit().info !== null)
  createComputed(() => { if (!sidebarOn()) untrack(() => leave('.sidebar')) })
  createComputed(() => { if (!infoOn()) untrack(() => leave('.info-panel')) })
  createEffect(on([sidebarOn, infoOn], keepKeyboard, { defer: true }))

  // A body edit only touches its row; anything that moves a note in the tree refreshes the lists.
  const onSaved = (m: NoteMeta) => {
    const prev = metas()[m.id] ?? notes().find((n) => n.meta.id === m.id)?.meta
    setMetas((all) => ({ ...all, [m.id]: m }))
    // The open note's own typing can't change who links to it. Loading a note saves nothing.
    if (m.id !== activeId() && prev?.updatedAt !== m.updatedAt) {
      clearTimeout(bumpTimer)
      bumpTimer = window.setTimeout(bump, 400)
    }
    const moved = !prev || prev.status !== m.status || prev.pinned !== m.pinned || prev.notebookId !== m.notebookId || prev.tags.join() !== m.tags.join() || prev.trashed !== m.trashed || prev.due !== m.due || !prev.template !== !m.template || JSON.stringify(prev.reminder) !== JSON.stringify(m.reminder)
    if (moved) { refetchNotes(); refetchTags(); refetchTrash() }
    else setNotes((list: NoteSummary[]) => list.map((n) => (n.meta.id === m.id ? { ...n, meta: m } : n)))
  }

  /** The vault may be busy for seconds. What is typed until the note is there is lost: it must not go into the one being left. */
  const made = <T,>(make: () => Promise<T>) => {
    if (document.activeElement?.closest('section, .info-panel')) letGo()
    making++
    return make().finally(() => { making-- })
  }
  const newNote = async (notebookId?: string | null) => {
    if (making) return // a second press would leave an empty note behind
    const mine = ++ticket
    try {
      // The open note's notebook; with a template open, Unfiled.
      const current = metas()[activeId() ?? '']
      const nb = notebookId !== undefined ? notebookId : current && !current.template ? current.notebookId : null
      const answer = made(() => api.createNote(nb))
      const had = document.activeElement
      const m = await answer
      refetchNotes()
      if (mine !== ticket) return keepKeyboard()
      setMode('notes')
      // Gone on to the palette or a dialog meanwhile, the person keeps the keyboard there.
      if (document.activeElement !== had) {
        place = null // a dialog hands it to this note when it closes
        return show(m.id)
      }
      letGo()
      start = { id: m.id, cursor: null, title: false } // with a cursor, so that a preview turns to the source
      open(m.id)
    } catch (e) { fail(e); keepKeyboard() }
  }
  const openMade = async (make: () => Promise<OpenedNote>, title: boolean) => {
    const mine = ++ticket
    const where = focused()
    try {
      const r = await made(make)
      refetchNotes()
      // Gone to another note, list or pane meanwhile: it must not take the focus.
      if (mine !== ticket || focused() !== where) return keepKeyboard()
      setMode('notes')
      if (!r.created) return show(r.id)
      place = null
      start = { id: r.id, cursor: r.cursor, title }
      open(r.id, where)
    } catch (e) { fail(e); keepKeyboard() }
  }
  // A second press while the first is on its way shares its answer, so there is one note.
  const asked = new Map<string, Promise<OpenedNote>>()
  // Typing held for a template goes first, so that it is in the new note.
  const once = (key: string, make: () => Promise<OpenedNote>) => {
    let answer = asked.get(key)
    if (!answer) asked.set(key, (answer = saves.flushAll().then(make).finally(() => asked.delete(key))))
    return answer
  }
  // No notebook: nobody chose one, and the core keeps a Personal template's note in Personal.
  const newFrom = (templateId: string) => openMade(() => once(templateId, () => api.newFromTemplate(templateId, null)), true)
  const openToday = () => openMade(() => once('today', () => api.dailyNote(null)), false)
  const newTemplate = () => openMade(async () => {
    const { id } = await api.setTemplate((await api.createNote(null)).id, true)
    return { id, cursor: null, created: true }
  }, true)
  const chooseDaily = (id: string | null) => {
    setDaily(id)
    api.setDailyTemplate(id).catch(fail).finally(refetchDaily)
  }
  const trashNote = (id: string) => api.trashNote(id).then(() => { closeEverywhere(id); refreshAll() }).catch(fail)
  const openWikilink = async (title: string) => {
    const hits = await api.search(`title:"${title.replace(/"/g, '')}"`).catch(() => [])
    const exact = hits.find((h) => h.meta.title.toLowerCase() === title.toLowerCase()) ?? hits[0]
    if (exact) open(exact.meta.id)
  }

  // The links to a note renamed here. The notes that link to it have another text once they are changed.
  const rename = createRename({
    changed: (ids) => {
      ids.forEach((id) => window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id } })))
      refreshAll()
    },
    fail: failOpen,
  })
  // Its bar moves the text. Not while a mouse button is down, nor before the second press of a double click: that
  // would select what is there by then, and the next letter replace it.
  // ponytail: 500 ms is the usual time for a double click; a slower one set in the system isn't told to a page
  const [pressing, setPressing] = createSignal(false)
  let letGoOf: number | undefined
  const onMouse = (e: MouseEvent | FocusEvent) => {
    const m = e as MouseEvent
    // On the press itself `buttons` can still say what it was before. A move also tells of a release nobody saw.
    if (e.type === 'mousedown' ? !m.button : e.type === 'mousemove' && m.buttons & 1) {
      clearTimeout(letGoOf)
      letGoOf = undefined
      setPressing(true)
    } else if (pressing()) {
      // Its own buttons answer at once: after the click, which is still to come.
      const onBar = e.target instanceof Element && !!e.target.closest('.rename-bar')
      letGoOf ??= window.setTimeout(() => { letGoOf = undefined; setPressing(false) }, onBar ? 0 : 500)
    }
  }
  // `blur` only of the window itself, not of what is in it.
  const mouse = [['mousedown', true], ['mousemove', true], ['mouseup', true], ['blur', false]] as const
  mouse.forEach(([type, first]) => window.addEventListener(type, onMouse, first))
  onCleanup(() => { mouse.forEach(([type, first]) => window.removeEventListener(type, onMouse, first)); clearTimeout(letGoOf) })
  const bar = createMemo<ReturnType<typeof rename.bar>>((last) => (pressing() ? last : rename.bar()))
  /** In the pane where the title was typed, or in the first that shows a note. */
  const renameBar = (where: PaneId) => {
    const b = bar()
    const shows = (id: PaneId) => { const open = pane(id)?.active; return !!open && !away().has(open) }
    return b && [b.pane as PaneId, 'p1', 'p2'].find((id) => shows(id as PaneId)) === where ? b : undefined
  }
  /** Its button has the keyboard, and goes: the note gets it. */
  const leaveBar = () => { if (document.activeElement?.closest('.rename-bar')) { letGo(); keepKeyboard() } }
  createComputed(on(bar, (b) => { if (!b) leaveBar() }, { defer: true }))

  // As the core compares titles (links.rs).
  const titleKey = (t: string) => t.trim().normalize('NFC').toLowerCase()
  /** `:e` opens only the note with that very title: what is typed next goes into it. Of two, the pinned one, else the last changed. */
  const editTitle = (title: string, where: PaneId) => {
    const [hit] = notes().filter((n) => titleKey(n.meta.title) === titleKey(title))
      .sort((a, b) => Number(b.meta.pinned) - Number(a.meta.pinned) || b.meta.updatedAt - a.meta.updatedAt)
    if (!hit) return setMissing(title)
    setMissing('')
    enter(hit.meta.id, where)
  }

  /** A command of Vim's `:` line. It is about the pane it was typed in, also when another has the app's focus. */
  const runVim = async (where: PaneId, noteId: string, command: VimCommand, arg?: string) => {
    if (command === 'save') return saves.flushAll()
    if (command === 'open') return arg ? editTitle(arg, where) : undefined
    if (command === 'saveClose') {
      const had = document.activeElement
      let lost = false
      const off = saves.onFailed((id) => { lost ||= id === noteId })
      await saves.flush(noteId)
      off()
      // The failure is on screen already, and the tab stays.
      if (lost) return
      // Gone on to a dialog or the other pane: the tab closes, and the keyboard stays there.
      if (document.activeElement !== had) return closeTab(where, noteId)
    }
    if (pane(where)?.active !== noteId || (command === 'split' && pane('p2'))) return
    setFocused(where)
    if (command === 'split') split()
    else closeActive()
  }

  const actions: Record<ShortcutId, () => unknown> = {
    palette: () => (palette() ? closePalette() : setPalette(true)),
    newNote: () => newNote(),
    today: openToday,
    closeTab: closeActive,
    save: () => activeId() && saves.flush(activeId()!),
    remind: () => remind(metas()[activeId() ?? '']),
    due: () => {
      if (!canRemind(metas()[activeId() ?? ''])) return
      showPanel('info')
      window.dispatchEvent(new Event(DUE_EVENT))
    },
    split: () => (pane('p2') ? unsplit() : split()),
    toggleSidebar: () => togglePanel('sidebar'),
    toggleInfo: () => togglePanel('info'),
    prevTab: () => stepTab(-1),
    nextTab: () => stepTab(1),
    focusPane1: () => focusPane('p1'),
    focusPane2: () => focusPane('p2'),
    // The preview needs the focus for the arrow keys to scroll it.
    togglePreview: () => { tellPane('preview'); tellPane('focus') },
    settings: () => openSettings(),
    shortcuts: () => setShortcutsOpen(true),
  }
  /** Whether the sidebar shows this list. */
  const onList = (m: SideMode) => sidebarOn() && mode() === m
  // Before the editor hears the key, so that one press does one thing.
  const onKey = (e: KeyboardEvent) => {
    const hit = matchShortcut(e)
    if (!hit) return
    // Nothing happens behind a dialog: what is typed there next, a passphrase for one, must not go into a note.
    if (dialogOpen()) return e.preventDefault()
    // In the editor Vim keeps the Ctrl keys it uses. ⌘ is never Vim's.
    if (hit.vim && e.ctrlKey && settings().editor.vim && (e.target as Element).closest?.('.cm-editor')) return
    e.preventDefault()
    // A held key acts once, but goes on through the tabs.
    if (e.repeat && hit.id !== 'prevTab' && hit.id !== 'nextTab') return
    const run = () => (palette() && hit.id !== 'palette' ? closePalette(actions[hit.id]) : actions[hit.id]())
    // Vim's prompt closes a tick after it loses the keyboard, and hands it to its editor. Ours comes after that.
    const prompt = (e.target as Element).closest?.<HTMLElement>('.cm-vim-panel input')
    if (!prompt) return run()
    prompt.blur()
    setTimeout(run)
  }
  // After Vim. A key it left alone must not reach the web view: Ctrl+P would print.
  const onKeyLate = (e: KeyboardEvent) => { if (matchShortcut(e)) e.preventDefault() }
  // The web view keeps one undo list for the whole page: with nothing left to undo in a field, it goes on in another, also in the note behind a dialog.
  const onUndo = (e: InputEvent) => {
    const at = document.activeElement
    const elsewhere = at === document.body ? dialogOpen() || palette() : !at?.contains(e.target as Element)
    if (elsewhere && e.inputType.startsWith('history')) e.preventDefault()
  }
  // The web view opens a dropped file or link in place of the app. What takes a drop has had it by now; a field takes a link as text, but not a file.
  const onDrop = (e: DragEvent) => {
    const types = e.dataTransfer?.types ?? []
    if (types.includes('Files') || (types.includes('text/uri-list') && !(e.target as Element).matches(':read-write'))) e.preventDefault()
  }
  // The web view's own menu has Refresh, which would take a recovery key off the screen. It stays where it has Copy or Paste instead:
  // in a field, on selected text and on a picture. Not on a link, whose Open Link would replace the app.
  const onMenu = (e: Event) => {
    const target = e.target as Element
    const picked = getSelection()
    // Its own text, not what lies somewhere inside it: the backdrop is around everything.
    const onPicked = !!picked?.toString() && [...target.childNodes].some((n) => n instanceof Text && picked.getRangeAt(0).intersectsNode(n))
    if (target.closest('a') || (!onPicked && !target.matches(':read-write, .preview img'))) e.preventDefault()
  }
  onMount(() => {
    api.recoveryKeyShown(false).catch(() => {}) // a reload took it off the screen
    api.unsavedRecoveryKey().then((key) => { if (key) openSettings('sync') }).catch(() => {})
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('keydown', onKeyLate)
    window.addEventListener('beforeinput', onUndo, true)
    window.addEventListener('dragover', onDrop)
    window.addEventListener('drop', onDrop)
    window.addEventListener('contextmenu', onMenu)
  })
  onCleanup(() => {
    window.removeEventListener('keydown', onKey, true)
    window.removeEventListener('keydown', onKeyLate)
    window.removeEventListener('beforeinput', onUndo, true)
    window.removeEventListener('dragover', onDrop)
    window.removeEventListener('drop', onDrop)
    window.removeEventListener('contextmenu', onMenu)
  })
  onCleanup(saves.onSaved(onSaved))
  // Other devices' changes arrived: refresh lists and reload open notes (pending edits are kept).
  const offSynced = listen('waymark://synced', async () => {
    refreshAll()
    refetchSync()
    refetchAgents()
    refetchDaily()
    // One it put right is hidden no more. (One found since is still in the lists.)
    api.vaultProblems().then((now) => mutateUnreadable((was) => was?.filter((id) => now.includes(id)))).catch(() => {})
    await refreshLock() // first: a note just locked must not be reloaded
    panes().forEach((p) => p.active && !away().has(p.active) && window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id: p.active } })))
  }).catch(() => () => {})
  // Closing: send what is still held here, which the Rust side can't see. An import that runs is told to end at once.
  const offQuit = listen('waymark://quit', async () => {
    const imported = stopImport()
    const lost = await saves.flushAllReporting()
    await rename.finish()
    await imported
    api.quitReady(lost ?? await saves.flushAllReporting())
  }).catch(() => () => {})
  const offOpenNote = listen<string>('waymark://open-note', (e) => { setMode('notes'); show(e.payload) }).catch(() => () => {})
  const onFocus = () => { if ((sync()?.folder || sync()?.server) && !sync()?.locked) api.syncNow().then(refetchSync).catch(refetchSync) }
  window.addEventListener('focus', onFocus)
  const [unreadable, { mutate: mutateUnreadable }] = createResource(() => api.vaultProblems().catch(() => []))
  const [saveError, { refetch: refetchSave }] = createResource(() => api.saveStatus().catch(() => null))
  const poll = setInterval(() => { refetchSync(); refetchSave(); refreshLock() }, 5000)
  onCleanup(() => { offSynced.then((f) => f()); offQuit.then((f) => f()).catch(() => {}); offOpenNote.then((f) => f()).catch(() => {}); window.removeEventListener('focus', onFocus); clearInterval(poll) })
  const syncLabel = () => {
    const s = sync()
    if (s?.server) return { text: serverLine(s), color: isSignedOut(s) ? 'var(--accent)' : s.error ? 'var(--coral)' : 'var(--teal)' }
    if (!s?.folder) return { text: 'Local only', color: 'var(--dim)' }
    if (s.locked) return { text: 'Sync paused: unlock', color: 'var(--accent)' }
    if (s.error) return { text: 'Sync problem', color: 'var(--coral)' }
    const name = s.folder.split(/[\\/]/).filter(Boolean).pop()
    return { text: `Synced · ${name}${s.lastSync ? ` · ${new Date(s.lastSync).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}` : ''}`, color: 'var(--teal)' }
  }
  onCleanup(saves.onHeld(() => setError('Your last typing is kept and will be added when you unlock this note.')))
  onCleanup(saves.onFailed((id, e) => {
    // Its tab closes by itself: this is all that is said, and nothing of a locked note is in it.
    if (isGone(e) || String(e).includes('deleted for good')) return setError("Couldn't save your last typing: the note was deleted for good.")
    setError(`Couldn't save “${titleOf(id) || 'Untitled'}”: ${e}. Showing the last saved version; recent typing was not kept.`)
    window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id } }))
  }))

  const words = () => { const b = bodies()[activeId() ?? '']?.trim(); return b ? b.split(/\s+/).length : 0 }

  return (
    <div style={{ height: '100%', display: 'flex', 'flex-direction': 'column' }}>
      <Show when={error()}>
        <div role="alert" style={{ padding: '8px 16px', background: '#3a1f1a', color: '#f3c2b5', display: 'flex', gap: '12px' }}>
          <span style={{ flex: 1 }}>{error()}</span><button onClick={() => setError('')}>Dismiss</button>
        </div>
      </Show>
      {/* Its own line, so that neither message hides the other. Settings shows it itself. */}
      <Show when={!settingsAt() && settingsNotice()}>
        <div role="alert" style={{ padding: '8px 16px', background: '#3a1f1a', color: '#f3c2b5', display: 'flex', gap: '12px' }}>
          <span style={{ flex: 1 }}>{settingsNotice()}</span><button onClick={dismissNotice}>Dismiss</button>
        </div>
      </Show>
      <Show when={unreadable()?.length}>
        <div role="alert" style={{ padding: '8px 16px', background: '#3a1f1a', color: '#f3c2b5' }}>
          {unreadable()!.length === 1 ? "1 note couldn't be read" : `${unreadable()!.length} notes couldn't be read`} and is hidden. Its file is still in the vault folder under notes/ ({unreadable()!.slice(0, 3).join(', ')}).
        </div>
      </Show>
      <Show when={saveError()}>
        <div role="alert" style={{ padding: '8px 16px', background: '#3a1f1a', color: '#f3c2b5' }}>{saveError()} Waymark keeps your edits in memory and retries; don't quit until this goes away.</div>
      </Show>
      {/* Inert behind a dialog: Tab can't get here, and nothing typed there does. */}
      <div inert={dialogOpen()} style={{ flex: 1, display: 'flex', 'min-height': 0, '--sidebar-w': `${fit().sidebar ?? 0}px`, '--info-w': `${fit().info ?? 0}px` }}>
        <div style={{ width: '44px', 'flex-shrink': 0, display: 'flex', 'flex-direction': 'column', 'align-items': 'center', gap: '6px', padding: '12px 0', background: 'var(--bg-rail)', 'border-right': '1px solid var(--line)' }}>
          <RailButton label="Notes" on={onList('notes')} onClick={() => goTo('notes')}><path d="M4 5a2 2 0 0 1 2-2h12v18H6a2 2 0 0 1-2-2z" /><path d="M8 3v18" /></RailButton>
          {/* A click here leaves the keyboard where it is, so that it goes back there afterwards. */}
          <div onMouseDown={(e) => e.preventDefault()} style={{ display: 'contents' }}>
            <RailButton label={`Search (${keysOf('palette')})`} onClick={() => setPalette(true)}><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></RailButton>
          </div>
          <RailButton label="Statuses" on={onList('status')} onClick={() => goTo('status')}><circle cx="12" cy="12" r="8" /><path d="m8.5 12 2.5 2.5 4.5-5" /></RailButton>
          <div style={{ position: 'relative' }}>
            <RailButton label="Reminders" on={onList('reminders')} onClick={() => goTo('reminders')}><path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M10 21h4" /></RailButton>
            <Show when={badge().count}>
              <span style={{ position: 'absolute', top: 0, right: 0, 'min-width': '14px', padding: '0 3px', 'border-radius': '7px', 'font-size': '10px', 'line-height': '14px', 'text-align': 'center', 'pointer-events': 'none', background: badge().overdue ? 'var(--coral)' : 'var(--bg-hover)', color: badge().overdue ? '#111418' : 'var(--text)' }}>{badge().count}</span>
            </Show>
          </div>
          <RailButton label="Tags" on={onList('tags')} onClick={() => goTo('tags')}><path d="M3 12V4h8l10 10-8 8z" /><circle cx="7.5" cy="8.5" r="1.5" /></RailButton>
          <RailButton label="Trash" on={onList('trash')} onClick={() => goTo('trash')}><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></RailButton>
          <div style={{ flex: 1 }} />
          {/* As with Search. */}
          <div onMouseDown={(e) => e.preventDefault()} style={{ display: 'contents' }}>
          <RailButton label="Privacy" onClick={() => openSettings()}><rect x="5" y="11" width="14" height="10" rx="2" /><path d="M8 11V7a4 4 0 0 1 8 0v4" /></RailButton>
          <RailButton label="Sync settings" onClick={() => openSettings('sync')}><path d="M20 12a8 8 0 0 1-14.3 4.9M4 12a8 8 0 0 1 14.3-4.9" /><path d="M18 3v4.5h-4.5M6 21v-4.5h4.5" /></RailButton>
          <RailButton label="Settings" onClick={() => openSettings()}><circle cx="12" cy="12" r="3" /><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2" /></RailButton>
          </div>
        </div>

        <Show when={sidebarOn()}>
          <Sidebar mode={mode()} notebooks={notebooks()} byBook={byBook()} notes={listed().notes} trash={trash()} tags={tags()} activeId={activeId()} agentsSeePersonal={agentsSee() ?? false}
            onOpen={(id) => open(id)} onNewNote={newNote} onSearch={() => setPalette(true)} onChanged={refreshAll}
            onTrash={trashNote}
            templates={listed().templates} onNewFrom={newFrom} onNewTemplate={newTemplate} onToday={openToday}
            onMeta={onSaved} onRemind={remind} onError={fail}
            onRestore={(id) => api.restoreNote(id).then((m) => { onSaved(m); refreshAll() }).catch(fail)}
            // Also after a failure, which may mean all but one: the new list closes the tabs of those that are gone.
            onEmptyTrash={() => api.emptyTrash().catch(fail).finally(refreshAll)}
            onNoteDropped={(id, nb) => api.updateMeta(id, { notebookId: nb }).then(onSaved).catch(fail)} />
          <Resizer label="Resize sidebar" grows="right" value={fit().sidebar!} min={PANEL_MIN} max={fit().sidebarMax} text={`${fit().sidebar} px`}
            onChange={(px) => batch(() => { setAskedPanel('sidebar'); setDraft({ sidebarWidth: px }) })} onCommit={commit}
            onReset={() => batch(() => { setAskedPanel('sidebar'); saveLayout({ sidebarWidth: DEFAULTS.layout.sidebarWidth }) })} />
        </Show>

        {/* Index, not For: a pane whose tabs change keeps its editor, with its cursor and undo. */}
        <Index each={panes()}>{(p, i) => (<>
          {/* Under twice the least width there is nothing to move. */}
          <Show when={i === 1 && fit().area >= 2 * PANE_MIN}>
            <Resizer label="Resize panes" grows="right" value={Math.round(fit().split * fit().area)} min={PANE_MIN} max={fit().area - PANE_MIN}
              text={`${Math.round(fit().split * 100)} / ${100 - Math.round(fit().split * 100)}`}
              onChange={(px) => setDraft({ split: px / fit().area })} onCommit={commit} onReset={() => saveLayout({ split: DEFAULTS.layout.split })} />
          </Show>
          <section aria-label={p().id === 'p1' ? 'Left pane' : 'Right pane'} onMouseDown={() => { setFocused(p().id); touch(p().active) }} onKeyDown={() => touch(p().active)} onWheel={() => touch(p().active)}
            style={{ flex: `${i ? 1 - fit().split : panes().length > 1 ? fit().split : 1} 1 0`, 'min-width': 0, display: 'flex', 'flex-direction': 'column', background: p().id === 'p1' ? 'var(--bg-pane)' : 'var(--bg-pane-2)', 'border-left': p().id === 'p2' ? '1px solid var(--line)' : 'none' }}>
            <div role="tablist" style={{ height: '38px', 'flex-shrink': 0, display: 'flex', 'align-items': 'center', gap: '2px', padding: '0 6px', background: 'var(--bg)', 'border-bottom': '1px solid var(--line)', overflow: 'hidden' }}>
              <For each={p().tabs}>{(id) => {
                const on = () => p().active === id
                return (
                  <div role="tab" aria-selected={on()} style={{ height: '28px', display: 'flex', 'align-items': 'center', gap: '6px', padding: '0 4px 0 10px', 'border-radius': '6px', 'min-width': 0, 'max-width': '200px',
                    background: on() ? 'var(--bg-sel)' : 'none', color: on() ? 'var(--text-strong)' : 'var(--muted)', 'box-shadow': on() && focused() === p().id ? 'inset 0 -2px 0 var(--accent)' : 'none' }}>
                    <button onClick={() => open(id, p().id)} style={{ overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{titleOf(id) || 'Untitled'}</button>
                    <button class="icon-btn" style={{ width: '20px', height: '20px' }} aria-label={`Close ${titleOf(id) || 'Untitled'}`} onClick={() => closeTab(p().id, id)}>×</button>
                  </div>
                )
              }}</For>
              <button class="icon-btn" aria-label="New note" onClick={() => { setFocused(p().id); newNote() }}>+</button>
            </div>
            <Show when={p().active} keyed fallback={
              <div style={{ flex: 1, display: 'flex', 'flex-direction': 'column', gap: '10px', 'align-items': 'center', 'justify-content': 'center', color: 'var(--faint)' }}>
                <button class="field" onClick={() => { setFocused(p().id); newNote() }}>New note ({keysOf('newNote')})</button>
                <span class="label">or press {keysOf('palette')} to open one</span>
              </div>}>
              {(noteId) => (
                <Show when={!away().has(noteId)} fallback={<LockedNote onUnlocked={refreshLock} />}>
                <EditorPane noteId={noteId} paneId={p().id} path={pathOf(noteId)} focused={focused() === p().id}
                  onFocus={() => setFocused(p().id)} onSaved={onSaved} onWikilink={openWikilink}
                  onVim={(command, arg) => runVim(p().id, noteId, command, arg)}
                  onBody={(t) => setBodies((b) => ({ ...b, [noteId]: t }))}
                  onCursor={(c) => { if (focused() === p().id) setCursor(c) }}
                  onVimMode={(m) => { if (focused() === p().id) setVimMode(m) }}
                  template={!!metas()[noteId]?.template} takeStart={takeStart}
                  onNewFromThis={metas()[noteId]?.trashed ? undefined : () => { setFocused(p().id); newFrom(noteId) }}
                  onTitleTyped={(before) => rename.typed(noteId, before)} onTitleLeft={() => rename.left(noteId, p().id)}
                  bar={<Show when={renameBar(p().id)}>{(b) => (
                    <RenameBar bar={b()} line={renameLine(b(), noteId, summaryOf(b().id)?.meta.title ?? '', locked().size > 0)}
                      onUpdate={() => { leaveBar(); rename.update(b()) }} onNotNow={() => rename.dismiss(b())} onUndo={() => rename.undo(b())} />
                  )}</Show>}
                  onSplit={p().id === 'p1' ? split : undefined} onError={failOpen} />
                </Show>
              )}
            </Show>
          </section>
        </>)}</Index>

        <Show when={infoOn()}>
          <Resizer label="Resize info panel" grows="left" value={fit().info!} min={PANEL_MIN} max={fit().infoMax} text={`${fit().info} px`}
            onChange={(px) => batch(() => { setAskedPanel('info'); setDraft({ infoWidth: px }) })} onCommit={commit}
            onReset={() => batch(() => { setAskedPanel('info'); saveLayout({ infoWidth: DEFAULTS.layout.infoWidth }) })} />
          <InfoPanel summary={summaryOf(activeId())} onRemind={remind} onLock={toggleLock} meta={metas()[activeId() ?? '']} body={bodies()[activeId() ?? ''] ?? ''} books={books()} onSaved={onSaved} onError={failOpen}
            onHistory={historyNote() ? (m) => setHistoryOf(m.id) : undefined}
            links={<Show when={!readable()?.template && readable()}>{(m) => (
              <LinksSection id={m().id} title={m().title} revision={revision()} books={books()} locked={locked()} onOpen={(id) => open(id)} onError={fail} />
            )}</Show>} />
        </Show>
      </div>

      <footer inert={dialogOpen()} style={{ height: '26px', 'flex-shrink': 0, display: 'flex', 'align-items': 'center', gap: '16px', padding: '0 14px', background: 'var(--bg-rail)', 'border-top': '1px solid var(--line)', 'font-size': '11px', color: 'var(--muted)' }}>
        <button onMouseDown={(e) => e.preventDefault()} onClick={() => openSettings('sync')} title={sync()?.error ?? undefined} style={{ display: 'flex', 'align-items': 'center', gap: '6px', 'font-size': '11px', color: 'var(--muted)' }}>
          <span aria-hidden="true" style={{ width: '6px', height: '6px', 'border-radius': '50%', background: syncLabel().color }} />{syncLabel().text}
        </button>
        <span>{listed().notes.length} notes</span>
        <span role="status" title={missing() ? `No note called “${missing()}”` : undefined} style={{ 'min-width': 0, overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{missing() && `No note called “${missing()}”`}</span>
        <div style={{ flex: 1 }} />
        <Show when={activeId()}>
          <span>{words()} words</span>
          <Show when={cursor()}><span>Ln {cursor()!.line}, Col {cursor()!.col}</span></Show>
        </Show>
        <button onMouseDown={(e) => e.preventDefault()} onClick={toggleVim} style={{ 'font-size': '11px', color: settings().editor.vim ? 'var(--accent)' : 'var(--muted)' }}>
          {!settings().editor.vim ? 'Vim off' : vimMode() ? `Vim · ${vimMode()}` : 'Vim'}
        </button>
      </footer>

      <Show when={settingsAt()}>
        <SettingsPanel start={settingsAt()!} templates={listed().templates} dailyTemplate={dailyTemplate() ?? null} onDailyTemplate={chooseDaily}
          onClose={closeSettings} onOpen={(id) => { closeSettings(); setMode('notes'); enter(id) }} />
      </Show>
      <Show when={shortcutsOpen()}><ShortcutsPanel onClose={() => setShortcutsOpen(false)} /></Show>
      <Show when={historyOf()} keyed>{(id) => (
        <HistoryDialog note={metas()[id]} revision={changedAt(id)} onClose={() => setHistoryOf(undefined)}
          onRestored={(m) => {
            setHistoryOf(undefined)
            onSaved(m)
            // The editor takes the old text as one change, so it can be undone.
            window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id } }))
          }} />
      )}</Show>
      <Show when={reminding()} keyed>{(m) => (
        <ReminderPanel note={m} onClose={(saved) => { setReminding(undefined); if (saved) onSaved(saved) }} />
      )}</Show>
      <Show when={palette()}>
        <Palette onClose={closePalette} onOpen={(id) => enter(id)} commands={[
          ...SHORTCUTS.flatMap(({ id, label, note, vim }) => (!id || id === 'palette' || (note && !activeId()) || ((id === 'remind' || id === 'due') && !canRemind(metas()[activeId()!])) ? [] : [
            // Not a key that is Vim's in the editor.
            { label, hint: vim && settings().editor.vim ? undefined : keysOf(id), run: actions[id] },
            ...(id === 'newNote' ? listed().templates.map((t) => ({ label: `New Note from Template: ${t.meta.title || 'Untitled'}`, run: () => newFrom(t.meta.id) })) : []),
          ])),
          { label: 'Toggle Vim', run: toggleVim },
          { label: 'Show Statuses', run: () => goTo('status') },
          { label: 'Show Reminders', run: () => goTo('reminders') },
          { label: 'Show Tags', run: () => goTo('tags') },
          { label: 'Show Trash', run: () => goTo('trash') },
          { label: 'Sync settings', run: () => openSettings('sync') },
          { label: 'Lock Now', run: lockNow },
          { label: 'Privacy', run: () => openSettings() },
          ...(historyNote() ? [{ label: 'Version History…', run: () => setHistoryOf(activeId()) }] : []),
          { label: 'Import Notes…', run: () => openSettings('import') },
          { label: 'Export to Markdown…', run: () => openSettings('export') },
          { label: 'When renaming a note…', run: () => openSettings('editor') },
          ...TABLE_COMMANDS.map(([label, action]) => ({ label, run: () => window.dispatchEvent(new CustomEvent('waymark:table', { detail: action })) })),
        ]} />
      </Show>
    </div>
  )
}
