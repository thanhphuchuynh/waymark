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
  const root = DOMPurify.sanitize(html, {
    FORBID_TAGS: ['style', 'form', 'button', 'textarea', 'select'],
    // DOMPurify's default list plus wm-img (images stored in the vault).
    ALLOWED_URI_REGEXP: /^(?:(?:https?|mailto|tel|wm-img):|[^a-z]|[a-z+.-]+(?:[^a-z+.\-:]|$))/i,
    RETURN_DOM: true,
  }) as HTMLElement
  // Work on elements, not the HTML string, so text that merely looks like an image tag is left alone.
  for (const img of [...root.querySelectorAll('img')]) {
    const src = img.getAttribute('src') ?? ''
    const vault = /^wm-img:\/\/([0-9a-f]{64})$/.exec(src)
    if (vault) img.setAttribute('src', imageUrl(vault[1]))
    else if (/^https?:/i.test(src)) {
      // A web image would tell its server you opened this note: show a link to it instead.
      const a = document.createElement('a')
      a.href = src
      a.className = 'remote-image'
      a.textContent = `🖼 ${img.getAttribute('alt') || src}`
      img.replaceWith(a)
    } else if (!src.startsWith('data:')) img.setAttribute('src', '')
  }
  return root.innerHTML
}

/** URL the webview loads a vault image from (`wm-img://localhost/…`, or `http://wm-img.localhost/…` on Windows). */
export function imageUrl(hash: string): string {
  try {
    return convertFileSrc(hash, 'wm-img')
  } catch {
    return `wm-img://localhost/${hash}`
  }
}
