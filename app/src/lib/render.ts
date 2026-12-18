import { convertFileSrc } from '@tauri-apps/api/core'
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
  const clean = DOMPurify.sanitize(html, {
    FORBID_TAGS: ['style', 'form', 'button', 'textarea', 'select'],
    // DOMPurify's default list plus wm-img (images stored in the vault).
    ALLOWED_URI_REGEXP: /^(?:(?:https?|mailto|tel|wm-img):|[^a-z]|[a-z+.-]+(?:[^a-z+.\-:]|$))/i,
  })
  // Only the exact `wm-img://<sha256>` form is mapped to the app's image URL; anything else is dropped.
  return clean.replace(/src="wm-img:\/\/([^"]*)"/g, (_, h: string) => (/^[0-9a-f]{64}$/.test(h) ? `src="${imageUrl(h)}"` : 'src=""'))
}

/** URL the webview loads a vault image from (`wm-img://localhost/…`, or `http://wm-img.localhost/…` on Windows). */
export function imageUrl(hash: string): string {
  try {
    return convertFileSrc(hash, 'wm-img')
  } catch {
    return `wm-img://localhost/${hash}`
  }
}
