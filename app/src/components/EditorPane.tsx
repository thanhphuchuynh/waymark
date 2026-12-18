import { autocompletion, type CompletionContext } from '@codemirror/autocomplete'
import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { ChangeSet, Compartment, EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { tags as t } from '@lezer/highlight'
import { vim } from '@replit/codemirror-vim'
import { basicSetup } from 'codemirror'
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from 'solid-js'
import { api, type NoteMeta, type Status } from '../api'
import { toTextChanges } from '../lib/changes'
import Preview from './Preview'

type Mode = 'edit' | 'split' | 'preview'
const STATUSES: [Status | '', string][] = [['', 'No status'], ['active', 'Active'], ['on_hold', 'On Hold'], ['completed', 'Completed'], ['dropped', 'Dropped']]

const highlight = HighlightStyle.define([
  { tag: t.heading, color: '#F2A93B', fontWeight: '600' },
  { tag: [t.monospace], color: '#5FC4A6' },
  { tag: [t.link, t.url], color: '#7AA7FF' },
  { tag: [t.processingInstruction, t.meta, t.contentSeparator, t.quote], color: '#858D99' },
  { tag: t.emphasis, fontStyle: 'italic' },
  { tag: t.strong, fontWeight: '600' },
  { tag: t.keyword, color: '#B79CF2' },
  { tag: t.string, color: '#5FC4A6' },
  { tag: t.comment, color: '#858D99' },
])

const theme = EditorView.theme({
  '&': { height: '100%', backgroundColor: 'var(--bg-editor)', color: 'var(--text-2)', fontSize: '13px' },
  '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '22px', padding: '16px 8px' },
  '.cm-content': { caretColor: 'var(--accent)' },
  '.cm-cursor': { borderLeftColor: 'var(--accent)', borderLeftWidth: '2px' },
  '.cm-gutters': { backgroundColor: 'var(--bg-editor)', color: '#4a515c', border: 'none' },
  '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: '#1a1e24' },
  '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: '#2d3a4f !important' },
  '.cm-tooltip': { backgroundColor: 'var(--bg-raise)', border: '1px solid var(--line-strong)' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { backgroundColor: '#2d3a4f', color: 'var(--text)' },
}, { dark: true })

export default function EditorPane(props: {
  noteId: string
  onSaved: (meta: NoteMeta) => void
  onWikilink: (title: string) => void
}) {
  let host!: HTMLDivElement
  let view: EditorView | undefined
  const vimSlot = new Compartment()
  const [meta, setMeta] = createSignal<NoteMeta>()
  const [text, setText] = createSignal('')
  const [mode, setMode] = createSignal<Mode>((localStorage.getItem('waymark.mode') as Mode) || 'split')
  const [vimOn, setVimOn] = createSignal(localStorage.getItem('waymark.vim') === '1')
  const [tagDraft, setTagDraft] = createSignal('')
  // Set only when a note loads, so a late save never overwrites what is being typed.
  const [titleDraft, setTitleDraft] = createSignal('')

  // Edits are composed into one pre-batch ChangeSet and sent at most every 300 ms.
  let pending: ChangeSet | null = null
  let pendingId = ''
  let timer: number | undefined
  let queue: Promise<unknown> = Promise.resolve()

  const saved = (m: NoteMeta) => { if (m.id === props.noteId) setMeta(m); props.onSaved(m) }

  const flush = () => {
    clearTimeout(timer)
    if (!pending) return queue
    const changes = toTextChanges(pending)
    const id = pendingId
    pending = null
    queue = queue.then(() => api.applyEdit(id, changes)).then(saved).catch(() => {
      // Out of sync with the stored note: reload it rather than lose track.
      if (id === props.noteId) load(id)
    })
    return queue
  }

  const wikiSource = async (ctx: CompletionContext) => {
    const m = ctx.matchBefore(/\[\[[^\]\n]*/)
    if (!m) return null
    const q = m.text.slice(2).trim()
    const hits = q ? await api.search(`title:"${q.replace(/"/g, '')}"`) : await api.listNotes({ trashed: false })
    return {
      from: m.from + 2,
      options: hits.filter((h) => h.meta.title).slice(0, 20).map((h) => ({ label: h.meta.title, apply: `${h.meta.title}]]` })),
    }
  }

  const makeState = (doc: string) => EditorState.create({
    doc,
    extensions: [
      vimSlot.of(vimOn() ? vim() : []),
      basicSetup,
      markdown({ base: markdownLanguage, codeLanguages: languages }),
      syntaxHighlighting(highlight),
      theme,
      EditorView.lineWrapping,
      autocompletion({ override: [wikiSource] }),
      EditorView.updateListener.of((u) => {
        if (!u.docChanged) return
        pending = pending ? pending.compose(u.changes) : u.changes
        pendingId = props.noteId
        setText(u.state.doc.toString())
        clearTimeout(timer)
        timer = window.setTimeout(flush, 300)
      }),
      EditorView.domEventHandlers({ blur: () => { flush() } }),
    ],
  })

  const load = async (id: string) => {
    const n = await api.note(id)
    if (id !== props.noteId) return
    setMeta(n.meta)
    setTitleDraft(n.meta.title)
    setText(n.body)
    view?.setState(makeState(n.body))
  }

  onMount(() => { view = new EditorView({ parent: host, state: makeState('') }) })
  createEffect(on(() => props.noteId, async (id) => { await flush(); load(id) }))
  onCleanup(() => { flush(); view?.destroy() })

  const pickMode = (m: Mode) => { setMode(m); localStorage.setItem('waymark.mode', m) }
  const toggleVim = () => {
    const on = !vimOn()
    setVimOn(on)
    localStorage.setItem('waymark.vim', on ? '1' : '0')
    view?.dispatch({ effects: vimSlot.reconfigure(on ? vim() : []) })
  }

  let titleTimer: number | undefined
  const onTitle = (v: string) => {
    clearTimeout(titleTimer)
    const id = props.noteId
    titleTimer = window.setTimeout(() => api.setTitle(id, v).then(saved), 300)
  }
  const addTags = () => {
    const extra = tagDraft().split(',').map((s) => s.trim()).filter(Boolean)
    if (!extra.length || !meta()) return
    setTagDraft('')
    api.updateMeta(props.noteId, { tags: [...meta()!.tags, ...extra] }).then(saved)
  }
  const removeTag = (tag: string) => api.updateMeta(props.noteId, { tags: meta()!.tags.filter((x) => x !== tag) }).then(saved)

  return (
    <main style={{ flex: 1, 'min-width': 0, display: 'flex', 'flex-direction': 'column', background: 'var(--bg-editor)' }}>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '10px', padding: '10px 20px', 'border-bottom': '1px solid var(--line)', 'flex-wrap': 'wrap' }}>
        <label style={{ flex: '1 1 240px', display: 'flex' }}>
          <span class="sr-only" style={{ position: 'absolute', width: '1px', height: '1px', overflow: 'hidden' }}>Title</span>
          <input
            value={titleDraft()}
            placeholder="Untitled"
            onInput={(e) => onTitle(e.currentTarget.value)}
            style={{ flex: 1, height: '32px', background: 'none', border: 0, 'font-size': '16px', 'font-weight': 600, color: 'var(--text-strong)' }}
          />
        </label>
        <label style={{ display: 'flex', 'align-items': 'center', gap: '6px', 'font-size': '12px', color: 'var(--muted)' }}>
          Status
          <select class="field" value={meta()?.status ?? ''} onChange={(e) => api.updateMeta(props.noteId, { status: (e.currentTarget.value || null) as Status | null }).then(saved)}>
            <For each={STATUSES}>{([v, l]) => <option value={v}>{l}</option>}</For>
          </select>
        </label>
        <button class="field" aria-pressed={meta()?.pinned ?? false} onClick={() => api.updateMeta(props.noteId, { pinned: !meta()?.pinned }).then(saved)}
          style={{ color: meta()?.pinned ? 'var(--accent)' : 'var(--muted)' }}>{meta()?.pinned ? 'Pinned' : 'Pin'}</button>
        <div class="seg" role="group" aria-label="View mode">
          <For each={['edit', 'split', 'preview'] as Mode[]}>{(m) =>
            <button aria-pressed={mode() === m} onClick={() => pickMode(m)}>{m[0].toUpperCase() + m.slice(1)}</button>}</For>
        </div>
      </div>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '6px', padding: '8px 20px', 'border-bottom': '1px solid var(--line)', 'flex-wrap': 'wrap' }}>
        <For each={meta()?.tags ?? []}>{(tag) =>
          <button class="chip" aria-label={`Remove tag ${tag}`} onClick={() => removeTag(tag)}>#{tag} ×</button>}</For>
        <label style={{ display: 'flex' }}>
          <span style={{ position: 'absolute', width: '1px', height: '1px', overflow: 'hidden' }}>Add tags</span>
          <input value={tagDraft()} placeholder="Add tag…" onInput={(e) => setTagDraft(e.currentTarget.value)}
            onKeyDown={(e) => { if (e.key === 'Enter') addTags() }} onBlur={addTags}
            style={{ height: '24px', background: 'none', border: 0, 'font-size': '12px', color: 'var(--text-2)' }} />
        </label>
      </div>
      <div style={{ flex: 1, display: 'flex', 'min-height': 0 }}>
        <div ref={host} style={{ flex: 1, 'min-width': 0, display: mode() === 'preview' ? 'none' : 'block', 'border-right': mode() === 'split' ? '1px solid var(--line)' : 'none', overflow: 'hidden' }} />
        <Show when={mode() !== 'edit'}>
          <Preview source={text()} onWikilink={props.onWikilink} />
        </Show>
      </div>
      <div style={{ height: '28px', display: 'flex', 'align-items': 'center', gap: '16px', padding: '0 20px', 'border-top': '1px solid var(--line)', 'font-size': '11px', color: 'var(--faint)' }}>
        <span>Markdown</span>
        <span>{text().trim() ? text().trim().split(/\s+/).length : 0} words</span>
        <div style={{ flex: 1 }} />
        <button onClick={toggleVim} aria-pressed={vimOn()} style={{ color: vimOn() ? 'var(--accent)' : 'var(--faint)', 'font-size': '11px' }}>{vimOn() ? 'Vim on' : 'Vim off'}</button>
      </div>
    </main>
  )
}
