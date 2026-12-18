// @vitest-environment jsdom
import { expect, test } from 'vitest'
import { renderMarkdown } from './render'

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
