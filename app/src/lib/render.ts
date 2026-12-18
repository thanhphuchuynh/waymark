import DOMPurify from 'dompurify'
import { Marked } from 'marked'

const escape = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)

const marked = new Marked({ gfm: true }, {
  extensions: [{
    name: 'wikilink',
    level: 'inline',
    start: (src: string) => src.indexOf('[['),
    tokenizer(src: string) {
      const m = /^\[\[([^\]\n]+)\]\]/.exec(src)
      if (m) return { type: 'wikilink', raw: m[0], title: m[1].trim() }
    },
    renderer: (t) => `<a href="#" class="wikilink" data-wikilink="${escape(t.title)}">${escape(t.title)}</a>`,
  }],
})

/** Markdown → sanitized HTML. The webview can call Tauri commands, so nothing executable survives. */
export function renderMarkdown(src: string): string {
  const html = marked.parse(src, { async: false }) as string
  return DOMPurify.sanitize(html, { FORBID_TAGS: ['style', 'form', 'button', 'textarea', 'select'] })
}
