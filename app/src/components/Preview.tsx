import { createEffect, createSignal, onCleanup } from 'solid-js'
import { cachedDrawing, draw, drawingKey, type Drawing, type Kind } from '../lib/diagrams'
import { renderMarkdown } from '../lib/render'

const SETTLE_MS = 600

export default function Preview(props: { source: string; noteId?: string; locked?: boolean; onWikilink: (title: string) => void; ref?: (el: HTMLElement) => void }) {
  const [html, setHtml] = createSignal('')
  // What this note shows, held here too: a full cache must not make it ask again and again.
  const held = new Map<string, Drawing>()
  let last: (Drawing | undefined)[] = [] // the diagrams by position: one stays while its new source is drawn
  let missing: [Kind, string][] = []
  let noteId: string | undefined
  let source: string | undefined
  let settle: ReturnType<typeof setTimeout> | undefined
  let paint: ReturnType<typeof setTimeout> | undefined
  let gone = false
  let again = false

  const render = () => {
    const before = last
    const used = new Set<string>()
    last = []
    missing = []
    setHtml(renderMarkdown(source!, (kind, text, index) => {
      const key = drawingKey(kind, text)
      used.add(key)
      let d = held.get(key) ?? cachedDrawing(kind, text)
      if (d) held.set(key, d)
      else {
        missing.push([kind, text])
        if (kind === 'mermaid' && before[index] && 'svg' in before[index]) d = before[index]
      }
      if (kind === 'mermaid') last[index] = d
      return d
    }))
    for (const key of held.keys()) if (!used.has(key)) held.delete(key)
  }

  const ask = () => {
    for (const [kind, text] of missing) {
      const key = drawingKey(kind, text)
      if (held.has(key)) continue // arrived, and not painted yet
      draw(kind, text).then((d) => {
        if (gone) return
        if (!d) return askAgain()
        held.set(key, d)
        // Pictures that arrive close together are painted once.
        paint ??= setTimeout(() => { paint = undefined; render() }, 50)
      })
    }
  }
  // Cleared for another note's lock: one new round, however many pictures were waiting.
  const askAgain = () => {
    if (again) return
    again = true
    queueMicrotask(() => { again = false; if (!gone) ask() })
  }

  createEffect(() => {
    const fresh = source === undefined || noteId !== props.noteId
    if (!fresh && source === props.source) return
    if (fresh) { last = []; held.clear() }
    noteId = props.noteId
    source = props.source
    clearTimeout(settle)
    render()
    // A note that opens is drawn at once; typing is drawn when it pauses.
    if (fresh) ask()
    else settle = setTimeout(ask, SETTLE_MS)
  })
  onCleanup(() => { gone = true; clearTimeout(settle); clearTimeout(paint) })

  const onClick = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a')
    if (!a) return
    e.preventDefault() // never navigate the app window away
    const title = a.getAttribute('data-wikilink')
    if (title) props.onWikilink(title)
  }
  // A locked note's images never leave the vault plain: no drag-out, no Save/Copy Image menu.
  const onImage = (e: Event) => { if (props.locked && (e.target as HTMLElement).closest('img')) e.preventDefault() }
  return <article ref={props.ref} tabIndex={-1} class="preview" classList={{ locked: !!props.locked }} style={{ flex: 1, 'min-width': 0 }} onClick={onClick}
    onDragStart={onImage} onContextMenu={onImage} innerHTML={html()} />
}
