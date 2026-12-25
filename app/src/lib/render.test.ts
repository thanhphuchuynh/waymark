// @vitest-environment jsdom
import { expect, test } from 'vitest'
import type { Token, Tokens } from 'marked'
import cases from '../test/cases/blocks.json'
import { marked, renderMarkdown } from './render'
import { renderMath } from './renderMath'

test('preview strips scripts and handlers', () => {
  const html = renderMarkdown('<script>alert(1)</script><img src=x onerror="alert(1)">\n\n# Hi')
  expect(html).not.toMatch(/<script|onerror/i)
  expect(html).toContain('<h1')
})

test('preview strips javascript: links', () => {
  expect(renderMarkdown('[x](javascript:alert(1))')).not.toMatch(/javascript:/i)
})

test('preview renders GFM task lists and tables', () => {
  expect(renderMarkdown('- [x] done')).toContain('type="checkbox"')
  expect(renderMarkdown('|a|b|\n|-|-|\n|1|2|')).toContain('<table')
})

test('wiki links become note links', () => {
  expect(renderMarkdown('see [[Sync protocol]]')).toContain('data-wikilink="Sync protocol"')
})

test('forms cannot navigate the app window away', () => {
  const html = renderMarkdown('<form action="https://evil.example"><button>Go</button><textarea></textarea><select></select></form>\n\n- [ ] task')
  expect(html).not.toMatch(/<form|<button|<textarea|<select/)
  expect(html).toContain('type="checkbox"') // GFM task lists still render
})

test('wm-img links become the app image URL; other schemes stay blocked', () => {
  const html = renderMarkdown('![shot](wm-img://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) <img src="javascript:alert(1)"> <img src="wm-img://../../etc">')
  expect(html).toContain('src="wm-img://localhost/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"')
  expect(html).not.toContain('javascript:')
  expect(html).not.toContain('etc')
})

test('wm-img text inside code is shown as written', () => {
  const html = renderMarkdown('`<img src="wm-img://foo">`')
  expect(html).toContain('src="wm-img://foo"')
})

test('web images do not load on their own (no tracking pixels); they become links', () => {
  const doc = new DOMParser().parseFromString(renderMarkdown('![logo](https://example.com/p.png)'), 'text/html')
  expect(doc.querySelector('img')).toBeNull()
  const a = doc.querySelector('a')!
  expect(a.getAttribute('href')).toBe('https://example.com/p.png')
  expect(a.textContent).toContain('logo')
})

const page = (html: string) => new DOMParser().parseFromString(html, 'text/html').body
const formulas = (src: string, tag: 'span' | 'div') => [...page(renderMarkdown(src)).querySelectorAll<HTMLElement>(`${tag}.math`)].map((e) => e.dataset.tex)

test.each(cases)('the shared case: $name', (c) => {
  expect(formulas(c.text, 'div')).toEqual(c.math)
  expect(formulas(c.text, 'span')).toEqual(c.inline)
  const diagrams: string[] = []
  renderMarkdown(c.text, (kind, source) => { if (kind === 'mermaid') diagrams.push(source); return undefined })
  expect(diagrams).toEqual(c.mermaid)
  // Top-level tables only, as GFM reads them: rows padded or cut to the header's width.
  const tables = (marked.lexer(c.text) as Token[]).filter((t): t is Tokens.Table => t.type === 'table')
    .map((t) => [t.header, ...t.rows].map((row) => row.map((cell) => cell.text)))
  const wanted = c.tables.map((t) => t.rows.map((row) => t.rows[0].map((_, i) => row[i] ?? '')))
  for (const table of tables) expect(wanted).toContainEqual(table)
  if (!/^ *([>*+-]|\d+[.)]) /m.test(c.text)) expect(tables).toHaveLength(c.tables.length)
})

test('a formula shows its source until it is drawn', () => {
  const body = page(renderMarkdown('a $x<y$ b\n\n$$\nz\n$$'))
  expect(body.querySelector('span.math code')!.textContent).toBe('$x<y$')
  expect(body.querySelector('div.math pre code')!.textContent).toBe('$$\nz\n$$')
})

test('a drawn formula keeps the classes, styles and svg of KaTeX through sanitizing', () => {
  const real = (kind: string, tex: string) => renderMath(tex, kind === 'block')
  const sup = page(renderMarkdown('$x^2$', real)).querySelector('.math')!
  expect(sup.getAttribute('role')).toBe('img')
  expect(sup.getAttribute('aria-label')).toBe('x^2')
  expect(sup.querySelector('.katex .msupsub [style*="top"]')).toBeTruthy()
  expect(page(renderMarkdown('$\\sqrt{x}$', real)).querySelector('.math svg path')).toBeTruthy()
})

test('only a huge inline formula gets the height limit', () => {
  const real = (kind: string, tex: string) => renderMath(tex, kind === 'block')
  const tall = (src: string) => page(renderMarkdown(src, real)).querySelector('.math')!.classList.contains('math-tall')
  expect(tall('$\\frac{a}{b}$')).toBe(false)
  expect(tall('$\\raisebox{40em}{up}$')).toBe(true)
  expect(tall('$\\rule{50em}{50em}$')).toBe(true)
})

test("a formula's HTML is sanitized like everything else", () => {
  const html = renderMarkdown('$x$', () => ({ html: '<span>ok<img src=x onerror="alert(1)"><script>x()</script></span>' }))
  expect(html).not.toMatch(/onerror|<script/)
})

test('a broken inline formula is its source in red and nothing else', () => {
  const el = page(renderMarkdown('$\\frac{1}{$', () => ({ error: 'nope' }))).querySelector('.math')!
  expect(el.classList.contains('math-error')).toBe(true)
  expect(el.innerHTML).toBe('<code>$\\frac{1}{$</code>')
})

test('a broken block formula has the message as text under its source', () => {
  const body = page(renderMarkdown('$$x$$', () => ({ error: '<img src=x onerror=alert(1)>' })))
  expect(body.querySelector('.math-error pre')!.textContent).toBe('$$x$$')
  expect(body.querySelector('.draw-error')!.textContent).toBe('<img src=x onerror=alert(1)>')
  expect(body.querySelector('img')).toBeNull()
})

test('an empty result leaves the source', () => {
  expect(page(renderMarkdown('$x$', () => ({ html: '' }))).querySelector('.math')!.textContent).toBe('$x$')
})

test('a ready diagram is one image with a data address, at most 2000 points high', () => {
  const body = page(renderMarkdown('```mermaid\npie\n```', () => ({ svg: '<svg/>', width: 300, height: 4000 })))
  const img = body.querySelector('img')!
  expect(img.getAttribute('src')).toBe('data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E')
  expect([img.getAttribute('width'), img.getAttribute('height')]).toEqual(['150', '2000'])
  expect(body.querySelector('pre, svg')).toBeNull()
})

test('a failed diagram is its code and the message as text', () => {
  const body = page(renderMarkdown('```mermaid\nnope\n```', () => ({ error: 'bad <img onerror=x>' })))
  expect(body.querySelector('pre code')!.textContent).toBe('nope')
  expect(body.querySelector('.draw-error')!.textContent).toBe('bad <img onerror=x>')
  expect(body.querySelector('img')).toBeNull()
})

test('other fences, unclosed diagrams and dollars in code stay as they were', () => {
  const none = () => { throw new Error('asked') }
  expect(renderMarkdown('```js\n1\n```', none)).toBe('<pre><code class="language-js">1\n</code></pre>\n')
  renderMarkdown('```mermaid\npie', none)
  renderMarkdown('````mermaid\npie\n```', none)
  expect(renderMarkdown('`$x$`', none)).toBe('<p><code>$x$</code></p>\n')
})

test.each([
  ['an = line', '$$\na\n=\nb\n$$'],
  ['a --- line', '$$\na\n---\nb\n$$'],
])('a formula block right under text stays one with %s, also in a list and a quote', (_, block) => {
  const tex = block.slice(3, -3)
  for (const prefix of ['', '- ', '> ']) {
    const indent = prefix === '- ' ? '  ' : prefix
    const src = prefix + ['Thus:', ...block.split('\n')].join(`\n${indent}`)
    expect(formulas(src, 'div'), src).toEqual([tex])
    expect(page(renderMarkdown(src)).querySelector('h1, h2'), src).toBeNull()
  }
})

test('an underline above a formula block, or under an unclosed one, is still a heading', () => {
  expect(page(renderMarkdown('Title\n===\n$$x$$')).querySelector('h1')!.textContent).toBe('Title')
  expect(page(renderMarkdown('Title\n---\n$$\nx\n$$')).querySelector('h2')!.textContent).toBe('Title')
  expect(page(renderMarkdown('Title\n$$\n===')).querySelector('h1')).toBeTruthy()
})

test('emphasis around a whole formula stays, one whose marks it crosses is dropped', () => {
  expect(page(renderMarkdown('_Let $x_{ij}$ be._')).querySelector('em .math')).toBeTruthy()
  expect(page(renderMarkdown('_a $b_ c$')).querySelector('em')).toBeNull()
})

test('a dollar after a letter outside the basic plane opens no formula', () => {
  for (const src of ['𝒳$a$', '𠀀$a$']) expect(formulas(src, 'span'), src).toEqual([])
})

test('a diagram mark written by hand in a paragraph leaves the paragraph', () => {
  const html = renderMarkdown('keep <code data-diagram="">x</code> this', () => ({ svg: '<svg/>', width: 1, height: 1 }))
  expect(page(html).textContent).toContain('keep x this')
})

test("a broken block's message is under its box, not inside it", () => {
  const body = page(renderMarkdown('$$x$$', () => ({ error: 'nope' })))
  expect(body.querySelector('.math-error + .draw-error')!.textContent).toBe('nope')
})
