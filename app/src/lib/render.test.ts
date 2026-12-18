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
