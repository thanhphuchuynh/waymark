import { convertFileSrc } from '@tauri-apps/api/core'
import DOMPurify from 'dompurify'
import { Marked, type Tokens } from 'marked'
import { cachedDrawing, type Drawing, type Kind } from './diagrams'

const escape = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)

// `$$x$$` alone on a line, or a `$$` line with another further down and no fence between them.
const BLOCK_MATH = /^ {0,3}\$\$(?:[ \t]*\n((?:(?! {0,3}(?:```|~~~))(?![ \t]*\$\$[ \t]*(?:\n|$))[^\n]*\n)*)[ \t]*\$\$|((?:(?!\$\$)[^\n])+)\$\$)[ \t]*(?:\n|$)/
// The same rule in every app, so prices and shell names stay text. Its look-behind is in the tokenizer.
const INLINE_MATH = /^\$(?=[^\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?![\p{L}\p{M}\p{N}${(]|_[\p{L}\p{N}_])/u

// Each whole formula, for what has to know where they are before they are read.
const ALL_FORMULAS = new RegExp(`(?<![\\\\$\\p{L}\\p{M}\\p{N}])${INLINE_MATH.source.slice(1)}`, 'gu')

/** A formula's place: its source, until the picture is put in after sanitizing. */
const mathHtml = (tag: 'span' | 'div', tex: string, shown: string) => {
  const code = `<code>${escape(shown)}</code>`
  return `<${tag} class="math math-${tag === 'div' ? 'block' : 'inline'}" data-tex="${escape(tex)}">${tag === 'div' ? `<pre>${code}</pre>` : code}</${tag}>`
}

export const marked = new Marked({ gfm: true }, {
  hooks: {
    // A `_` or `*` in a formula neither opens nor closes emphasis: hide the formulas from that search.
    emStrongMask: (src: string) => src.replace(ALL_FORMULAS, (m) => 'a'.repeat(m.length)),
  },
  tokenizer: {
    // A line of `=` or `---` in a formula would make a heading of everything above it: a closed
    // `$$` block that starts above the underline wins.
    lheading(src: string) {
      const cap = this.rules.block.lheading.exec(src)
      if (!cap) return undefined
      const heading = cap[0].trimEnd()
      for (const m of heading.slice(0, heading.lastIndexOf('\n')).matchAll(/^ {0,3}\$\$/gm)) {
        if (BLOCK_MATH.test(src.slice(m.index))) return undefined
      }
      return false // marked's own rule
    },
  },
  renderer: {
    // A diagram is a closed ```mermaid fence: while one is typed, the rest of the note stays as it is.
    code({ raw, lang, text }: Tokens.Code) {
      const fence = /^ {0,3}(`{3,}|~{3,})/.exec(raw)?.[1]
      if (!fence || lang?.trim().toLowerCase() !== 'mermaid') return false
      const lines = raw.trimEnd().split('\n')
      const last = lines[lines.length - 1].trim()
      if (lines.length < 2 || !last.startsWith(fence) || last !== fence[0].repeat(last.length)) return false
      return `<pre><code class="language-mermaid" data-diagram="">${escape(text)}</code></pre>\n`
    },
  },
  extensions: [{
    name: 'blockMath',
    level: 'block',
    start(src: string) {
      // No further than the next empty line, where the paragraph ends anyway: marked asks for
      // every paragraph, and searching the whole note each time is quadratic.
      const blank = src.search(/\n[ \t]*\n/)
      const m = /\n {0,3}\$\$/.exec(blank < 0 ? src : src.slice(0, blank))
      if (m) return m.index + 1
    },
    tokenizer(src: string) {
      const m = BLOCK_MATH.exec(src)
      if (m) return { type: 'blockMath', raw: m[0], tex: (m[1] ?? m[2]).trim() }
    },
    renderer: (t) => (t.tex ? mathHtml('div', t.tex, t.raw.trim()) : `<p>${escape(t.raw.trim())}</p>\n`),
  }, {
    name: 'inlineMath',
    level: 'inline',
    start: (src: string) => src.indexOf('$'),
    tokenizer(src: string, tokens) {
      // A `$` right after a word, a backslash or another `$` doesn't open a formula.
      // The look-behind form: `[…]$` misses a letter outside the basic plane in V8.
      if (/(?<=[\\$\p{L}\p{M}\p{N}])$/u.test(tokens[tokens.length - 1]?.raw ?? '')) return
      const m = INLINE_MATH.exec(src)
      if (m) return { type: 'inlineMath', raw: m[0], tex: m[1] }
    },
    renderer: (t) => mathHtml('span', t.tex, t.raw),
  }, {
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

// A formula's HTML is sanitized once, not at every key press.
const clean = new WeakMap<Drawing, string>()
const MAX_HEIGHT = 2000
const TALL_EM = 20

/** Puts the pictures that are ready into their places; `index` counts the diagrams from the top. */
function putDrawings(root: HTMLElement, drawn: (kind: Kind, source: string, index: number) => Drawing | undefined) {
  const message = (text: string) => {
    const p = document.createElement('p')
    p.className = 'draw-error'
    p.textContent = text
    return p
  }
  root.querySelectorAll('pre > code[data-diagram]').forEach((code, index) => {
    const d = drawn('mermaid', code.textContent!, index)
    if (!d) return
    if ('error' in d) return code.parentElement!.after(message(d.error))
    if (!('svg' in d)) return
    // Always an image: script in an SVG image never runs, and it loads nothing.
    const img = document.createElement('img')
    img.className = 'diagram'
    img.alt = 'Diagram'
    const scale = Math.min(1, MAX_HEIGHT / d.height)
    img.width = Math.ceil(d.width * scale)
    img.height = Math.ceil(d.height * scale)
    img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(d.svg)}`
    code.parentElement!.replaceWith(img)
  })
  for (const el of root.querySelectorAll<HTMLElement>('span.math[data-tex], div.math[data-tex]')) {
    const tex = el.dataset.tex!
    const block = el.tagName === 'DIV'
    const d = drawn(block ? 'block' : 'inline', tex, -1)
    if (!d) continue
    if ('error' in d) {
      el.classList.add('math-error')
      if (block) el.after(message(d.error)) // below the box, which clips and scrolls
    } else if ('html' in d && d.html) {
      let html = clean.get(d)
      if (html === undefined) clean.set(d, (html = DOMPurify.sanitize(d.html, { FORBID_TAGS: ['style'] })))
      el.setAttribute('role', 'img')
      el.setAttribute('aria-label', tex)
      el.innerHTML = html
      // A limit on its height takes a formula off the line's baseline, so only a huge one gets it.
      if ([...el.querySelectorAll<HTMLElement>('.katex-strut')].some((s) => parseFloat(s.style.height) > TALL_EM)) el.classList.add('math-tall')
    }
  }
}

/** Markdown → sanitized HTML. The webview can call Tauri commands, so nothing executable survives. */
export function renderMarkdown(
  src: string,
  drawn: (kind: Kind, source: string, index: number) => Drawing | undefined = cachedDrawing,
): string {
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
  putDrawings(root, drawn)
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
