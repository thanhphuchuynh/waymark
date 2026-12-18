import { EditorState } from '@codemirror/state'
import { expect, test } from 'vitest'
import { formatChange } from './format'

const run = (doc: string, from: number, to: number, kind: Parameters<typeof formatChange>[1]) => {
  const s = EditorState.create({ doc, selection: { anchor: from, head: to } })
  return s.update(formatChange(s, kind)).state.doc.toString()
}

test('bold wraps the selection', () => {
  expect(run('hello world', 0, 5, 'bold')).toBe('**hello** world')
})

test('heading replaces an existing heading prefix on the line', () => {
  expect(run('## Title', 3, 3, 'h1')).toBe('# Title')
})

test('task list prefixes every selected line', () => {
  expect(run('a\nb', 0, 3, 'task')).toBe('- [ ] a\n- [ ] b')
})

test('note link wraps selection in [[ ]]', () => {
  expect(run('Sync protocol', 0, 13, 'link')).toBe('[[Sync protocol]]')
})
