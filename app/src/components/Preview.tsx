import { renderMarkdown } from '../lib/render'

export default function Preview(props: { source: string; onWikilink: (title: string) => void }) {
  const onClick = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a')
    if (!a) return
    e.preventDefault() // never navigate the app window away
    const title = a.getAttribute('data-wikilink')
    if (title) props.onWikilink(title)
  }
  return <article class="preview" style={{ flex: 1, 'min-width': 0 }} onClick={onClick} innerHTML={renderMarkdown(props.source)} />
}
