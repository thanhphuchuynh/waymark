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
