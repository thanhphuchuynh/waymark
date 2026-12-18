import { ChangeSet } from '@codemirror/state'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { afterEach, beforeEach, expect, test } from 'vitest'
import { flushThenExit, saves } from './saves'

let calls: { cmd: string; args: any }[] = []
let failNext = false
beforeEach(() => {
  calls = []
  failNext = false
  mockIPC((cmd, args: any) => {
    calls.push({ cmd, args })
    if (failNext) { failNext = false; throw new Error('disk full') }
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

test('before the app quits, unsaved work is sent and only then does it exit', async () => {
  saves.edit('n1', insert(0, 0, 'last words'))
  saves.title('n1', 'Final')
  await flushThenExit()
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit', 'set_title', 'exit_app'])
})
