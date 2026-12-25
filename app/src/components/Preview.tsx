import { renderMarkdown } from '../lib/render'

export default function Preview(props: { source: string; locked?: boolean; onWikilink: (title: string) => void }) {
  const onClick = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a')
    if (!a) return
    e.preventDefault() // never navigate the app window away
    const title = a.getAttribute('data-wikilink')
    if (title) props.onWikilink(title)
  }
  // A locked note's images never leave the vault plain: no drag-out, no Save/Copy Image menu.
  const onImage = (e: Event) => { if (props.locked && (e.target as HTMLElement).closest('img')) e.preventDefault() }
  return <article class="preview" classList={{ locked: !!props.locked }} style={{ flex: 1, 'min-width': 0 }} onClick={onClick}
    onDragStart={onImage} onContextMenu={onImage} innerHTML={renderMarkdown(props.source)} />
}
