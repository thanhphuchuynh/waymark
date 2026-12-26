import { autocompletion, type CompletionContext } from '@codemirror/autocomplete'
import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { ChangeSet, Compartment, EditorState, Text } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { tags as t } from '@lezer/highlight'
import { getCM, vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { children, createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show, batch } from 'solid-js'
import { api, isGone, type NoteMeta } from '../api'
import { changesBetween } from '../lib/changes'
import { editorLook, tabKeys } from '../lib/editorKeys'
import { formatChange, type FormatKind } from '../lib/format'
import { saves } from '../lib/saves'
import { settings } from '../lib/settings'
import { Mirrored, runTable, tableEditing, type TableAction } from '../lib/tables'
import { VIM_EVENT, type VimCommand } from '../lib/vimCommands'
import { placeholderChips } from '../lib/templates'
import { GOTO_EVENT } from './InfoPanel'
import Preview from './Preview'

type Mode = 'source' | 'preview'
export type Cursor = { line: number; col: number }
/** Edits made in one pane, replayed into any other pane showing the same note. */
const MIRROR_EVENT = 'waymark:mirror'
/** Ask every pane showing a note to reload it from the Vault (after a failed save). */
export const RELOAD_EVENT = 'waymark:reload'
/** For the focused pane: `'preview'` flips source and preview, `'focus'` puts the keyboard in it. */
export const PANE_EVENT = 'waymark:pane'

const FORMATS: { kind: FormatKind; glyph: string; label: string; weight?: number }[] = [
  { kind: 'h1', glyph: 'H1', label: 'Heading 1', weight: 600 }, { kind: 'h2', glyph: 'H2', label: 'Heading 2', weight: 600 },
  { kind: 'h3', glyph: 'H3', label: 'Heading 3', weight: 600 }, { kind: 'bold', glyph: 'B', label: 'Bold', weight: 700 },
  { kind: 'italic', glyph: 'I', label: 'Italic' }, { kind: 'strike', glyph: 'S', label: 'Strikethrough' },
  { kind: 'bullet', glyph: '•', label: 'Bullet list' }, { kind: 'numbered', glyph: '1.', label: 'Numbered list' },
  { kind: 'task', glyph: '☐', label: 'Task list' }, { kind: 'link', glyph: '[[ ]]', label: 'Link a note' },
  { kind: 'code', glyph: '</>', label: 'Code block' },
]

const highlight = HighlightStyle.define([
  { tag: t.heading, color: 'var(--accent)', fontWeight: '600' },
  { tag: [t.monospace], color: '#5FC4A6' },
  { tag: [t.link, t.url], color: '#7AA7FF' },
  { tag: [t.processingInstruction, t.meta, t.contentSeparator, t.quote], color: '#7A7E85' },
  { tag: t.emphasis, fontStyle: 'italic' },
  { tag: t.strong, fontWeight: '600' },
  { tag: t.strikethrough, textDecoration: 'line-through' },
  { tag: t.keyword, color: '#B79CF2' },
  { tag: t.string, color: '#5FC4A6' },
  { tag: t.comment, color: '#7A7E85' },
])

const theme = EditorView.theme({
  '&': { height: '100%', backgroundColor: 'var(--bg-pane)', color: 'var(--text-2)' },
  '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.7', padding: '4px 0 24px' },
  '.cm-content': { caretColor: 'var(--accent)' },
  '.cm-cursor': { borderLeftColor: 'var(--accent)', borderLeftWidth: '2px' },
  '.cm-gutters': { backgroundColor: 'var(--bg-pane)', color: 'var(--dim)', border: 'none' },
  '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: '#26282c66' },
  '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: '#3a4558 !important' },
  '.cm-tooltip': { backgroundColor: 'var(--bg-raise)', border: '1px solid var(--line-strong)' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { backgroundColor: '#3a4558', color: 'var(--text)' },
  '.cm-fat-cursor': { background: 'var(--accent) !important' },
  // A template's chips. CodeMirror has its own grey style for this class, and highlighting colours the spans inside.
  '.cm-placeholder': { display: 'inline', userSelect: 'text', verticalAlign: 'baseline', borderRadius: '4px', padding: '1px 3px', background: '#619dfc38', color: '#a9c6ff' },
  '.cm-placeholder span': { color: 'inherit' },
}, { dark: true })

/** An editor whose note isn't there yet. The filter is for Vim, which looks at `readOnly` only here and there. */
const loading = [EditorState.readOnly.of(true), EditorState.changeFilter.of(() => false)]

export default function EditorPane(props: {
  noteId: string
  paneId: string
  path: string
  focused: boolean
  onFocus: () => void
  onSaved: (meta: NoteMeta) => void
  onBody: (text: string) => void
  onCursor: (c: Cursor) => void
  onVimMode: (mode: string | null) => void
  onWikilink: (title: string) => void
  onSplit?: () => void
  /** A command of Vim's `:` line, typed in this pane's editor. */
  onVim: (command: VimCommand, arg?: string) => void
  onError?: (e: unknown) => void
  /** Shows the placeholder chips, and the banner if a note can be made from it (`onNewFromThis`). */
  template: boolean
  /** Not for one in the Trash. */
  onNewFromThis?: () => void
  /** Something was typed in the title, which was `before` until then. */
  onTitleTyped?: (before: string) => void
  /** The title isn't being typed in any more: the person went elsewhere, or the note closes. Not when only the window lost the focus. */
  onTitleLeft?: () => void
  /** Shown between the title and the text. */
  bar?: JSX.Element
  /** For a note just made: where its cursor goes, and whether the title is typed first. Without a cursor it only takes the keyboard. */
  takeStart?: (id: string) => { cursor?: number | null; title: boolean; quiet?: boolean } | undefined
}) {
  let host!: HTMLDivElement
  let view: EditorView | undefined
  let titleInput!: HTMLInputElement
  let article: HTMLElement | undefined
  let disposed = false
  const vimSlot = new Compartment()
  const chipSlot = new Compartment()
  const lookSlot = new Compartment()
  const loadSlot = new Compartment()
  const [text, setText] = createSignal('')
  const [locked, setLocked] = createSignal(false)
  const [shownId, setShownId] = createSignal('') // the note `text` belongs to
  const [ready, setReady] = createSignal(false) // the editor holds `props.noteId`, and not the note before or none
  const [mode, setMode] = createSignal<Mode>((localStorage.getItem(`waymark.mode.${props.paneId}`) as Mode) || (props.paneId === 'p2' ? 'preview' : 'source'))
  const vimOn = createMemo(() => settings().editor.vim)
  // Made again only for a change of the editor's settings: each new theme adds its rules to the page for good.
  const editorSettings = createMemo(() => settings().editor)
  const look = createMemo(() => editorLook(editorSettings()))
  const typing = () => !vimOn() || !!(view && getCM(view)?.state.vim?.insertMode)
  // Set only when a note loads, so a late save never overwrites what is being typed.
  const [titleDraft, setTitleDraft] = createSignal('')

  // Saving goes through the shared per-note queue (lib/saves); this pane only feeds it.
  const flush = () => saves.flush(props.noteId)

  const wikiSource = async (ctx: CompletionContext) => {
    const m = ctx.matchBefore(/\[\[[^\]\n]*/)
    if (!m) return null
    const q = m.text.slice(2).trim().replace(/"/g, '')
    const hits = q ? await api.search(`title:"${q}"`) : await api.listNotes({ trashed: false })
    return {
      from: m.from + 2,
      options: hits.filter((h) => h.meta.title && !h.meta.template).slice(0, 20).map((h) => ({ label: h.meta.title, apply: `${h.meta.title}]]` })),
    }
  }

  let vimMode: string | null = null
  const reportVim = (mode: string | null) => { vimMode = mode; props.onVimMode(mode) }
  const attachVim = () => {
    if (!view || !vimOn()) return reportVim(null)
    reportVim('NORMAL')
    getCM(view)?.on('vim-mode-change', (e: { mode: string }) => reportVim(e.mode.toUpperCase()))
  }

  const reportCursor = (s: EditorState) => {
    const head = s.selection.main.head
    const line = s.doc.lineAt(head)
    props.onCursor({ line: line.number, col: head - line.from + 1 })
  }

  let wantsFocus = false
  /** Gives the text the keyboard, once it is there. Until then nothing has it, so that no letter ends up in another note. */
  const focusText = () => {
    if (ready()) return view?.focus()
    wantsFocus = true
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
  }

  // Where the pictures still being stored go. The vault may be busy for seconds, so what is typed meanwhile moves them along.
  const spots = new Set<{ at: number }>()
  /** Stores pasted/dropped image files in the vault and inserts their links at `pos`. */
  const insertImages = (v: EditorView, files: FileList | File[] | undefined, pos: number) => {
    const images = [...(files ?? [])].filter((f) => f.type.startsWith('image/'))
    if (!images.length || v.state.readOnly) return false
    const id = props.noteId
    const spot = { at: pos }
    spots.add(spot)
    v.dispatch({ selection: { anchor: pos } })
    Promise.all(images.map(async (f) => api.addImage(id, new Uint8Array(await f.arrayBuffer()))))
      .then((hashes) => {
        const insert = hashes.map((h) => `![](wm-img://${h})\n`).join('')
        if (disposed) return addToEnd(id, insert)
        const changes = v.state.changes({ from: spot.at, insert })
        v.dispatch({ changes, selection: v.state.selection.map(changes, 1) }) // a caret at that very place goes after them
      })
      .catch((e) => props.onError?.(`The picture wasn't added: ${isGone(e) ? 'the note was deleted for good.' : e}`))
      .finally(() => spots.delete(spot))
    return true
  }
  /** For a note this pane has left. Another pane may show it by now. */
  const addToEnd = async (id: string, text: string) => {
    await saves.flush(id)
    const { body, version } = await api.note(id)
    const insert = body && !body.endsWith('\n') ? `\n${text}` : text
    props.onSaved((await api.applyEdit(id, [{ from: body.length, to: body.length, insert }], version)).meta)
    window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id } }))
  }

  const makeState = (doc: string) => EditorState.create({
    doc,
    extensions: [
      loadSlot.of(ready() ? [] : loading),
      vimSlot.of(vimOn() ? vim() : []),
      basicSetup,
      // Before markdown(), whose own ↩ has the same precedence.
      tableEditing(typing),
      tabKeys(typing),
      markdown({ base: markdownLanguage, codeLanguages: languages }),
      syntaxHighlighting(highlight),
      theme,
      lookSlot.of(look()),
      chipSlot.of(props.template ? placeholderChips : []),
      EditorView.lineWrapping,
      autocompletion({ override: [wikiSource] }),
      EditorView.updateListener.of((u) => {
        if (u.selectionSet || u.docChanged) reportCursor(u.state)
        if (!u.docChanged) return
        spots.forEach((s) => { s.at = u.changes.mapPos(s.at) })
        const body = u.state.doc.toString()
        setText(body)
        props.onBody(body)
        if (u.transactions.some((t) => t.annotation(Mirrored))) return
        saves.edit(props.noteId, u.changes)
        window.dispatchEvent(new CustomEvent(MIRROR_EVENT, { detail: { id: props.noteId, origin: props.paneId, changes: u.changes.toJSON() } }))
      }),
      EditorView.domEventHandlers({
        blur: () => { flush() },
        // The window showed the other pane's until now.
        focus: (_, v) => { props.onFocus(); props.onVimMode(vimMode); reportCursor(v.state) },
        paste: (e, v) => insertImages(v, e.clipboardData?.files, v.state.selection.main.head),
        drop: (e, v) => insertImages(v, e.dataTransfer?.files, v.posAtCoords({ x: e.clientX, y: e.clientY }) ?? v.state.selection.main.head),
      }),
    ],
  })

  let failed = false // to load `props.noteId`: a click tries again, and so does giving the pane the keyboard
  let titlesTyped = 0
  const load = async (id: string, reload = false) => {
    failed = false
    const titles = titlesTyped, doc = view?.state.doc // before the flush: what is typed during it isn't in it
    await saves.flush(id)
    let n
    // Locked meanwhile: the app swaps this pane for the placeholder.
    // A reload's failure stays quiet: it must not replace why the typing wasn't saved.
    try { n = await api.note(id) } catch (e) {
      if (id === props.noteId) failed = !ready()
      return reload || disposed ? undefined : props.onError?.(e)
    }
    if (disposed || id !== props.noteId) return
    // Typed on meanwhile: the answer may be from before that, and would take it out of the editor.
    if (reload && ready() && (view?.state.doc !== doc || titlesTyped !== titles)) return load(id, true)
    // Edits typed in another pane while this one was loading are not in n.body yet.
    let body = n.body.replace(/\r\n?/g, '\n') // as the editor keeps it
    saves.setVersion(id, n.version, n.body)
    const p = saves.pending(id)
    if (p) try { body = p.apply(Text.of(body.split('\n'))).toString() } catch { /* stale: show the saved body */ }
    setTitleDraft(n.meta.title)
    setLocked(!!n.meta.locked)
    batch(() => { setShownId(id); setText(body) })
    props.onSaved(n.meta)
    props.onBody(body)
    if (ready() && view) {
      // Same note, new content from elsewhere: apply just the difference so cursor and undo survive.
      const changes = view.state.changes(changesBetween(view.state.doc.toString(), body))
      if (changes.empty) return
      view.dispatch({ changes, annotations: Mirrored.of(true) })
      // To the other pane at once: its next letter is sent as one in this text.
      window.dispatchEvent(new CustomEvent(MIRROR_EVENT, { detail: { id, origin: props.paneId, changes: changes.toJSON() } }))
      return
    }
    setReady(true)
    view?.setState(makeState(body))
    attachVim()
    if (wantsFocus && document.activeElement === document.body && mode() === 'source') view?.focus()
    wantsFocus = false
    const start = props.takeStart?.(id)
    if (!start || !view) return
    // Behind a dialog or the palette it only puts the cursor.
    if (start.cursor === undefined) return !start.quiet && document.activeElement === document.body ? (mode() === 'source' ? view : article)?.focus() : undefined
    if (!start.quiet && mode() !== 'source') pickMode('source')
    // The core counts a Windows line end as two characters, the editor as one.
    const cursor = start.cursor == null ? body.length : n.body.slice(0, start.cursor).replace(/\r\n/g, '\n').length
    view.dispatch({ selection: { anchor: Math.min(cursor, view.state.doc.length) }, scrollIntoView: true })
    if (start.quiet) return
    if (start.title) { titleInput.focus(); titleInput.select() } // typing replaces the template's title
    else view.focus()
  }

  const onMirror = (e: Event) => {
    const { id, origin, changes } = (e as CustomEvent).detail
    if (id !== props.noteId || origin === props.paneId || !view) return
    const cs = ChangeSet.fromJSON(changes)
    if (ready() && cs.length === view.state.doc.length) view.dispatch({ changes: cs, annotations: Mirrored.of(true) })
    else load(id, true) // this copy drifted, or is still loading: resync from the Vault, keeping cursor and undo
  }
  const onReload = (e: Event) => { if ((e as CustomEvent).detail.id === props.noteId) load(props.noteId, true) }
  const onTitleMirror = (e: Event) => {
    const { id, origin, title } = (e as CustomEvent).detail
    if (id === props.noteId && origin !== props.paneId) { titlesTyped++; setTitleDraft(title) }
  }
  const onGoto = (e: Event) => {
    const { id, line } = (e as CustomEvent).detail
    if (id !== props.noteId || !props.focused || !view) return
    if (mode() !== 'source') pickMode('source')
    const pos = view.state.doc.line(Math.min(line, view.state.doc.lines)).from
    view.dispatch({ selection: { anchor: pos }, scrollIntoView: true })
    focusText()
  }
  // The palette's table commands go to the focused pane, in the source.
  const onTable = (e: Event) => {
    if (!props.focused || !view) return
    if (mode() !== 'source') pickMode('source')
    runTable(view, (e as CustomEvent<TableAction>).detail)
    focusText()
  }
  const onPane = (e: Event) => {
    if (!props.focused) return
    if ((e as CustomEvent<'preview' | 'focus'>).detail === 'preview') return pickMode(mode() === 'source' ? 'preview' : 'source')
    if (failed) load(props.noteId)
    if (mode() === 'source') focusText()
    else article?.focus()
  }

  onMount(() => {
    view = new EditorView({ parent: host, state: makeState('') })
    host.addEventListener(VIM_EVENT, (e) => {
      const { command, arg } = (e as CustomEvent).detail
      // Vim goes on using the editor after the command returns, and `:q` destroys it.
      queueMicrotask(() => props.onVim(command, arg))
    })
    window.addEventListener(MIRROR_EVENT, onMirror)
    window.addEventListener(RELOAD_EVENT, onReload)
    window.addEventListener('waymark:title', onTitleMirror)
    window.addEventListener(GOTO_EVENT, onGoto)
    window.addEventListener('waymark:table', onTable)
    window.addEventListener(PANE_EVENT, onPane)
  })
  createEffect(on(() => props.noteId, (id) => {
    setReady(false)
    view?.dispatch({ effects: loadSlot.reconfigure(loading) })
    load(id)
  }))
  createEffect(on(vimOn, (v) => { view?.dispatch({ effects: vimSlot.reconfigure(v ? vim() : []) }); attachVim() }, { defer: true }))
  createEffect(on(look, (l) => view?.dispatch({ effects: lookSlot.reconfigure(l) }), { defer: true }))
  createEffect(on(() => props.template, (t) => view?.dispatch({ effects: chipSlot.reconfigure(t ? placeholderChips : []) }), { defer: true }))
  onCleanup(() => {
    disposed = true
    flush()
    props.onTitleLeft?.()
    window.removeEventListener(MIRROR_EVENT, onMirror)
    window.removeEventListener(RELOAD_EVENT, onReload)
    window.removeEventListener('waymark:title', onTitleMirror)
    window.removeEventListener(GOTO_EVENT, onGoto)
    window.removeEventListener('waymark:table', onTable)
    window.removeEventListener(PANE_EVENT, onPane)
    view?.destroy()
  })

  const pickMode = (m: Mode) => { setMode(m); localStorage.setItem(`waymark.mode.${props.paneId}`, m); if (m === 'source') focusText() }
  const applyFormat = (k: FormatKind) => {
    if (!view) return
    if (mode() !== 'source') pickMode('source')
    view.dispatch(formatChange(view.state, k))
    focusText()
  }

  const bar = children(() => props.bar)
  // It takes its room from the text, at the bottom: the line with the cursor, often just clicked, stays in sight.
  createEffect(on(bar, (el) => {
    if (!(el instanceof HTMLElement) || !view || document.activeElement !== view.contentDOM) return
    const { head } = view.state.selection.main, line = view.coordsAtPos(head), { bottom } = view.scrollDOM.getBoundingClientRect()
    if (line && line.bottom > bottom && line.top - el.offsetHeight < bottom) view.dispatch({ effects: EditorView.scrollIntoView(head) })
  }, { defer: true }))

  const onTitle = (v: string) => {
    props.onTitleTyped?.(titleDraft())
    titlesTyped++
    setTitleDraft(v)
    saves.title(props.noteId, v)
    window.dispatchEvent(new CustomEvent('waymark:title', { detail: { id: props.noteId, origin: props.paneId, title: v } }))
    if (document.activeElement !== titleInput) props.onTitleLeft?.() // an input method ended after the field was left
  }

  return (
    <div onMouseDown={() => { props.onFocus(); if (failed) load(props.noteId) }} style={{ flex: 1, 'min-height': 0, display: 'flex', 'flex-direction': 'column' }}>
      <div style={{ height: '36px', 'flex-shrink': 0, display: 'flex', 'align-items': 'center', gap: '10px', padding: '0 12px 0 16px', 'border-bottom': '1px solid var(--line)' }}>
        <span style={{ flex: 1, 'font-family': 'var(--mono)', 'font-size': '12px', color: 'var(--muted)', overflow: 'hidden', 'text-overflow': 'ellipsis', 'white-space': 'nowrap' }}>{props.path}</span>
        <div role="group" aria-label="View" style={{ display: 'flex', padding: '2px', gap: '2px', 'border-radius': '7px', background: 'var(--bg)', border: '1px solid var(--line)' }}>
          <button aria-label="Markdown source" aria-pressed={mode() === 'source'} onClick={() => pickMode('source')}
            style={{ width: '28px', height: '22px', 'border-radius': '5px', 'font-family': 'var(--mono)', 'font-size': '11px', background: mode() === 'source' ? '#2f3136' : 'none', color: mode() === 'source' ? 'var(--text-strong)' : 'var(--muted)' }}>&lt;/&gt;</button>
          <button aria-label="Preview" aria-pressed={mode() === 'preview'} onClick={() => pickMode('preview')}
            style={{ width: '28px', height: '22px', 'border-radius': '5px', display: 'flex', 'align-items': 'center', 'justify-content': 'center', background: mode() === 'preview' ? '#2f3136' : 'none', color: mode() === 'preview' ? 'var(--text-strong)' : 'var(--muted)' }}>
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" /><circle cx="12" cy="12" r="3" /></svg>
          </button>
        </div>
        <Show when={props.onSplit}>
          <button class="icon-btn" aria-label="Open in split pane" onClick={() => props.onSplit!()}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M12 4v16" /></svg>
          </button>
        </Show>
      </div>
      <Show when={mode() === 'source'}>
        <div role="toolbar" aria-label="Formatting" style={{ height: '34px', 'flex-shrink': 0, display: 'flex', 'align-items': 'center', gap: '4px', padding: '0 12px', 'border-bottom': '1px solid var(--line)', 'overflow-x': 'auto', 'scrollbar-width': 'none', 'white-space': 'nowrap' }}>
          <For each={FORMATS}>{(f) =>
            <button class="icon-btn" aria-label={f.label} title={f.label} onMouseDown={(e) => e.preventDefault()} onClick={() => applyFormat(f.kind)}
              style={{ width: 'auto', 'min-width': '26px', padding: '0 4px', 'font-size': '12px', 'font-weight': f.weight ?? 400, 'font-style': f.kind === 'italic' ? 'italic' : 'normal' }}>{f.glyph}</button>}</For>
        </div>
      </Show>
      <Show when={props.template && props.onNewFromThis}>
        <div role="note" class="template-banner">
          <span style={{ flex: 1, 'min-width': '180px' }}>
            <b>This is a template.</b> New notes made from it copy its text, tags and status, and fill in <code>{'{{date}}'}</code>, <code>{'{{time}}'}</code>, <code>{'{{title}}'}</code> and <code>{'{{cursor}}'}</code>.
          </span>
          <button class="field" style={{ height: '24px', 'font-size': '12px' }} onClick={() => props.onNewFromThis!()}>New Note from This</button>
        </div>
      </Show>
      <label style={{ display: 'flex', padding: '14px 22px 4px' }}>
        <span class="sr-only">Title</span>
        <input ref={titleInput} value={titleDraft()} placeholder="Untitled" readOnly={!ready()} onInput={(e) => onTitle(e.currentTarget.value)} onFocus={props.onFocus}
          onBlur={() => { if (document.activeElement !== titleInput) props.onTitleLeft?.() }}
          style={{ flex: 1, height: '34px', background: 'none', border: 0, outline: 'none', 'font-size': '20px', 'font-weight': 600, 'letter-spacing': '-0.01em', color: 'var(--text-strong)' }} />
      </label>
      {bar()}
      <div style={{ flex: 1, display: 'flex', 'min-height': 0 }}>
        <div ref={host} style={{ flex: 1, 'min-width': 0, display: mode() === 'source' ? 'block' : 'none', overflow: 'hidden', padding: '0 8px' }} />
        <Show when={mode() === 'preview'}>
          <Preview ref={(el) => (article = el)} source={text()} noteId={shownId()} locked={locked()} onWikilink={props.onWikilink} />
        </Show>
      </div>
    </div>
  )
}
