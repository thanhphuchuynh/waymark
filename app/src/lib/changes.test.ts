import { ChangeSet, EditorState } from '@codemirror/state'
import { expect, test } from 'vitest'
import { applyChanges, changesBetween, toTextChanges } from './changes'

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

test('the editor counts a Windows line end as one character, the note as two', () => {
  const body = 'a\r\nbb\r\n\r\nc\nd'
  const doc = body.replace(/\r\n/g, '\n')
  for (let from = 0; from <= doc.length; from++) {
    for (let to = from; to <= doc.length; to++) {
      const cs = ChangeSet.of([{ from, to, insert: 'x' }], doc.length)
      const [c] = toTextChanges(cs, body)
      const saved = body.slice(0, c.from) + c.insert + body.slice(c.to)
      expect(saved.replace(/\r\n/g, '\n')).toBe(doc.slice(0, from) + 'x' + doc.slice(to))
      expect(saved).not.toMatch(/\r(?!\n)/)
    }
  }
})

test('a text that changed elsewhere: one change for each link, or one for all of it', () => {
  const same = (old: string, body: string, changes: number) => {
    const made = changesBetween(old, body)
    expect(applyChanges(old, made)).toBe(body)
    expect(made).toHaveLength(changes)
  }
  same('a [[Old]] b [[Plan]]\n[[old]] c', 'a [[New one]] b [[Plan]]\n[[New one]] c', 2)
  same('[[Cũ]][[Cũ]]', '[[M]][[M]]', 2)
  same('a [[Old]] b', 'a [[Old]] b', 0)
  same('', 'a', 1)
  // Something else changed too, a link came or went, or it is none.
  same('a [[Old]] b [[Old]]', 'a [[New]] bc [[New]]', 1)
  same('a [[Old]] b', 'a [[New]] [[New]] b', 1)
  same('a [[Old]] b', 'a b', 1)
  same('a [[]] b [[Old', 'a [[New]] b [[New', 1)
})
