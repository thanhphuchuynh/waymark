import { EditorState } from '@codemirror/state'
import { expect, test } from 'vitest'
import { toTextChanges } from './changes'

test('composed batch uses pre-batch UTF-16 offsets', () => {
  const s = EditorState.create({ doc: 'a😀b' })
  const c1 = s.changes({ from: 3, to: 4, insert: 'c' }) // replace b
  const c2 = c1.compose(s.update({ changes: c1 }).state.changes({ from: 0, insert: 'X' }))
  expect(toTextChanges(c2)).toEqual([
    { from: 0, to: 0, insert: 'X' },
    { from: 3, to: 4, insert: 'c' },
  ])
})

test('multi-line insert keeps newlines', () => {
  const s = EditorState.create({ doc: '' })
  expect(toTextChanges(s.changes({ from: 0, insert: 'a\nb' }))).toEqual([{ from: 0, to: 0, insert: 'a\nb' }])
})
