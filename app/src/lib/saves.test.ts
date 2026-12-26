import { ChangeSet } from '@codemirror/state'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { afterEach, beforeEach, expect, test } from 'vitest'
import { saves } from './saves'

let calls: { cmd: string; args: any }[] = []
let failNext = false
let onApply: (() => void) | undefined
beforeEach(() => {
  calls = []
  failNext = false
  onApply = undefined
  mockIPC((cmd, args: any) => {
    calls.push({ cmd, args })
    if (failNext) { failNext = false; throw new Error('disk full') }
    const meta = { id: args.id, title: args.title ?? '', notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 1 }
    if (cmd === 'apply_edit') onApply?.()
    if (cmd === 'apply_edit') return { meta, version: `v-after-${calls.length}` }
    return { id: args.id, title: args.title ?? '', notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 1 }
  })
})
afterEach(() => { saves.reset(); clearMocks() })

const insert = (len: number, at: number, text: string) => ChangeSet.of({ from: at, insert: text }, len)

test('edits from any pane compose into one ordered batch per note', async () => {
  saves.edit('n1', insert(0, 0, 'ab'))
  saves.edit('n1', insert(2, 2, 'c'))
  await saves.flush('n1')
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit'])
  expect(calls[0].args.changes).toEqual([{ from: 0, to: 0, insert: 'abc' }])
})

test('a failed save reports the error and drops batches built on top of it', async () => {
  const failed: string[] = []
  const off = saves.onFailed((id) => failed.push(id))
  failNext = true
  saves.edit('n1', insert(0, 0, 'ab'))
  const first = saves.flush('n1')
  saves.edit('n1', insert(2, 2, 'c')) // offsets assume 'ab' landed
  await saves.flush('n1')
  await first
  off()
  expect(failed).toEqual(['n1'])
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit'])
  expect(saves.pending('n1')).toBeNull()
})

test('flushAll sends unsaved titles and edits for every note', async () => {
  saves.edit('n1', insert(0, 0, 'x'))
  saves.title('n2', 'Draft')
  await saves.flushAll()
  expect(calls.map((c) => `${c.cmd}:${c.args.id}`).sort()).toEqual(['apply_edit:n1', 'set_title:n2'])
})

test('edits reach the core on the next tick, without waiting for a pause in typing', async () => {
  saves.edit('n1', insert(0, 0, 'x'))
  await new Promise((r) => setTimeout(r, 5))
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit'])
})

test('each batch carries the version its offsets refer to', async () => {
  saves.setVersion('n1', 'v0', '')
  saves.edit('n1', insert(0, 0, 'a'))
  await saves.flush('n1')
  saves.edit('n1', insert(1, 1, 'b'))
  await saves.flush('n1')
  expect(calls.map((c) => c.args.base)).toEqual(['v0', 'v-after-1'])
})

test('a reload while a save is on its way: later edits of a note with Windows line ends go to the right place', async () => {
  saves.setVersion('n1', 'v0', 'a\r\nb\r\nc')
  onApply = () => saves.setVersion('n1', 'v1', 'ab\r\nc') // has the save in it already
  saves.edit('n1', ChangeSet.of({ from: 1, to: 2 }, 5))
  await saves.flush('n1')
  onApply = undefined
  saves.edit('n1', insert(4, 4, '!'))
  await saves.flush('n1')
  expect(calls.map((c) => c.args.changes)).toEqual([[{ from: 1, to: 3, insert: '' }], [{ from: 5, to: 5, insert: '!' }]])
})

test('the text kept for a note with Windows line ends goes when the note locks, after the saves that need it', async () => {
  saves.setVersion('n1', 'v0', 'a\r\nb')
  saves.edit('n1', insert(3, 3, 'c'))
  saves.forget(['n1', 'never opened'])
  await saves.flush('n1')
  saves.edit('n1', insert(4, 4, 'd'))
  await saves.flush('n1')
  expect(calls.map((c) => c.args.changes[0].from)).toEqual([4, 4]) // the second doesn't know the line end
})
