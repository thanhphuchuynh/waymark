// @vitest-environment jsdom
import { ChangeSet } from '@codemirror/state'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { api, type LinkEdit, type NoteMeta, type Renamed } from '../api'
import { createRename, type RenameBarState, renameLine } from './rename'
import { saves } from './saves'

const edit = (id: string, title = 'New', links = 1): LinkEdit =>
  ({ id, title, version: 'v1', undo: Array.from({ length: links }, (_, i) => ({ from: i, to: i, insert: 'Old' })) })
const asks = (ask: number): Renamed => ({ ask, edits: [] })
/** An answer that comes when it is told to. */
const later = <T,>() => { let answer!: (v: T) => void; return { promise: new Promise<T>((r) => { answer = r }), answer: (v: T) => answer(v) } }

const renamed = vi.spyOn(api, 'renamed'), renameLinks = vi.spyOn(api, 'renameLinks'), undoRenameLinks = vi.spyOn(api, 'undoRenameLinks'), onRename = vi.spyOn(api, 'onRename')
const setup = () => {
  const changed = vi.fn(), fail = vi.fn()
  return { ...createRename({ changed, fail }), changed, fail }
}
beforeEach(() => {
  saves.reset()
  renamed.mockReset().mockResolvedValue(asks(1))
  renameLinks.mockReset()
  undoRenameLinks.mockReset()
  onRename.mockReset().mockResolvedValue('ask')
})
afterEach(() => { vi.useRealTimers() })

test('what the bar says', () => {
  const line = (b: Partial<RenameBarState>, open = 'n1', locked = false) =>
    renameLine({ id: 'n1', pane: 'p1', from: 'Old', phase: 'ask', notes: 3, edits: [], ...b }, open, 'New', locked)
  expect(line({ notes: 1 })).toBe('1 note links to “Old”.')
  expect(line({})).toBe('3 notes link to “Old”.')
  expect(line({ phase: 'updating' })).toBe('3 notes link to “Old”.')
  expect(line({}, 'n2')).toBe('3 notes link to “Old”, now “New”.')
  expect(line({}, 'n1', true)).toBe("3 notes link to “Old”. Locked notes aren't checked.")
  expect(line({}, 'n2', true)).toBe("3 notes link to “Old”, now “New”. Locked notes aren't checked.")
  expect(line({ phase: 'done', edits: [edit('a')] }, 'n2', true)).toBe('Updated 1 link')
  expect(line({ phase: 'done', edits: [edit('a'), edit('b', 'New', 2)] })).toBe('Updated 3 links')
})

test('asks once, when the title is left', async () => {
  const r = setup()
  r.typed('n1', 'Old'); r.typed('n1', 'N'); r.typed('n1', 'Ne')
  expect(renamed).not.toHaveBeenCalled()
  await r.left('n1', 'p2')
  expect(renamed.mock.calls).toEqual([['n1', 'Old']])
  expect(r.bar()).toEqual({ id: 'n1', pane: 'p2', from: 'Old', phase: 'ask', notes: 1, edits: [] })
  r.dismiss()
  expect(r.bar()).toBeUndefined()
  await r.left('n1', 'p2')
  expect(renamed).toHaveBeenCalledTimes(1)
  // Nothing was typed in this one.
  await r.left('n2', 'p2')
  expect(renamed).toHaveBeenCalledTimes(1)
})

test('the first title counts until there is an answer, or a title that a link can hold', async () => {
  const r = setup()
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  renamed.mockResolvedValueOnce(null)
  r.typed('n1', 'Newer'); await r.left('n1', 'p1')
  expect(r.bar()).toBeUndefined()
  r.typed('n1', 'a ]] b'); await r.left('n1', 'p1')
  expect(renamed.mock.calls.map((c) => c[1])).toEqual(['Old', 'Old', 'Old', 'Old'])
  expect(r.bar()?.from).toBe('Old')
  // Nothing links there: the next rename counts from the title this one gave.
  renamed.mockResolvedValue(asks(0))
  await r.left('n1', 'p1')
  expect(r.bar()).toBeUndefined()
  r.typed('n1', 'Newest'); await r.left('n1', 'p1')
  expect(renamed.mock.lastCall).toEqual(['n1', 'Newest'])
})

test('a question about another note takes the place of the first', async () => {
  const r = setup()
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  r.typed('n2', 'Two'); await r.left('n2', 'p1')
  expect(r.bar()).toMatchObject({ id: 'n2', from: 'Two' })
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  expect(renamed.mock.lastCall).toEqual(['n1', 'New'])
})

test('no question for a title that is typed on, or was refused, while the vault is busy', async () => {
  const r = setup(), first = later<Renamed>()
  renamed.mockReturnValueOnce(first.promise)
  r.typed('n1', 'Old')
  const left = r.left('n1', 'p1')
  await vi.waitFor(() => expect(renamed).toHaveBeenCalled())
  r.typed('n1', 'New')
  first.answer(asks(2))
  await left
  expect(r.bar()).toBeUndefined()
  await r.left('n1', 'p1')
  expect(r.bar()?.from).toBe('Old')
})

test('Update Links, and a title typed on meanwhile', async () => {
  const r = setup(), answer = later<LinkEdit[]>()
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  renameLinks.mockReturnValueOnce(answer.promise)
  const update = r.update()
  expect(r.bar()).toMatchObject({ phase: 'updating', notes: 1 })
  void r.update() // a second press
  r.dismiss()
  await vi.waitFor(() => expect(renameLinks).toHaveBeenCalledWith('n1', 'Old'))
  r.typed('n1', 'New')
  answer.answer([edit('n2'), edit('n3')])
  await update
  expect(renameLinks).toHaveBeenCalledTimes(1)
  expect(r.bar()).toMatchObject({ phase: 'done', edits: [edit('n2'), edit('n3')] })
  expect(r.changed.mock.calls).toEqual([[['n2', 'n3']]])
  await r.left('n1', 'p1')
  expect(renamed.mock.lastCall).toEqual(['n1', 'New'])
})

test('an update that changes nothing', async () => {
  const r = setup()
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  renameLinks.mockResolvedValue([])
  // They are there, but can't be changed: said, and the question stays.
  await r.update()
  expect(r.fail.mock.calls).toEqual([["The notes that link to it can't be changed."]])
  expect(r.bar()).toMatchObject({ phase: 'ask', notes: 1 })
  // None is left.
  renamed.mockResolvedValue(asks(0))
  await r.update()
  expect(r.bar()).toBeUndefined()
  expect(r.fail).toHaveBeenCalledTimes(1)
  expect(r.changed).not.toHaveBeenCalled()
  // The note is gone: the question goes with it.
  renamed.mockResolvedValue(asks(1))
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  renameLinks.mockRejectedValue('not found: note n1')
  await r.update()
  expect(r.bar()).toBeUndefined()
})

test('Always update says so for ten seconds, also when the title is left twice', async () => {
  vi.useFakeTimers()
  const r = setup()
  renamed.mockImplementation(async (_, old) => (old === 'Old' ? { ask: 0, edits: [edit('n2', 'New', 2)] } : asks(0)))
  r.typed('n1', 'Old')
  await Promise.all([r.left('n1', 'p1'), r.left('n1', 'p1')])
  expect(r.bar()).toMatchObject({ phase: 'done', edits: [edit('n2', 'New', 2)] })
  expect(r.changed.mock.calls).toEqual([[['n2']]])
  vi.advanceTimersByTime(9_900)
  expect(r.bar()).toBeTruthy()
  vi.advanceTimersByTime(200)
  expect(r.bar()).toBeUndefined()
  // The first one's end isn't the second's.
  renamed.mockResolvedValue({ ask: 0, edits: [edit('n2')] })
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  vi.advanceTimersByTime(6_000)
  r.typed('n1', 'Newer'); await r.left('n1', 'p1')
  vi.advanceTimersByTime(6_000)
  expect(r.bar()).toBeTruthy()
})

test('an update ends the rename: a title an agent gives the note later asks nothing', async () => {
  const r = setup()
  renameLinks.mockResolvedValue([edit('n2')])
  r.typed('n1', 'Old'); await r.left('n1', 'p1'); await r.update()
  await r.left('n1', 'p1')
  expect(renamed).toHaveBeenCalledTimes(1)
  renamed.mockResolvedValue({ ask: 0, edits: [edit('n2', 'Newer')] }) // Always update
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  await r.left('n1', 'p1')
  expect(renamed.mock.calls).toEqual([['n1', 'Old'], ['n1', 'New']])
})

test('a title that is typed on before its turn comes: nothing until it is left again', async () => {
  const r = setup(), busy = later<string | null>()
  vi.spyOn(saves, 'flushAllReporting').mockReturnValueOnce(busy.promise)
  r.typed('n1', 'Old')
  const first = r.left('n1', 'p1'), second = r.left('n1', 'p1') // the second waits for the first
  r.typed('n1', 'New p')
  busy.answer(null)
  await Promise.all([first, second])
  expect(renamed).not.toHaveBeenCalled()
  await r.left('n1', 'p1')
  expect(renamed.mock.calls).toEqual([['n1', 'Old']])
})

test('Undo gives the links back once', async () => {
  const r = setup()
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  renameLinks.mockResolvedValue([edit('n2'), edit('n3')])
  await r.update()
  undoRenameLinks.mockRejectedValueOnce('disk full').mockResolvedValue(['n2'])
  await r.undo()
  expect(r.fail.mock.calls).toEqual([['disk full']])
  expect(r.bar()?.phase).toBe('done')
  const undo = r.undo()
  expect(r.bar()).toBeUndefined()
  await Promise.all([undo, r.undo()])
  expect(undoRenameLinks.mock.calls).toEqual([[[edit('n2'), edit('n3')]], [[edit('n2'), edit('n3')]]])
  expect(r.changed.mock.lastCall).toEqual([['n2']])
})

test('typing held for any note goes first, and a save that failed is spoken of once', async () => {
  const r = setup(), order: string[] = []
  vi.spyOn(api, 'applyEdit').mockImplementation(async () => { order.push('apply_edit'); return { meta: {} as NoteMeta, version: 'v1', held: false } })
  renameLinks.mockImplementation(async () => { order.push('rename_links'); return [edit('n2')] })
  r.typed('n1', 'Old'); await r.left('n1', 'p1')
  saves.edit('n2', ChangeSet.of({ from: 0, insert: 'x' }, 0))
  await r.update()
  expect(order).toEqual(['apply_edit', 'rename_links'])
  vi.spyOn(api, 'setTitle').mockRejectedValue('disk full')
  renamed.mockRejectedValue('disk full')
  saves.title('n1', 'Newer'); r.typed('n1', 'New')
  await r.left('n1', 'p1')
  expect(r.fail).not.toHaveBeenCalled()
  r.typed('n1', 'New'); await r.left('n1', 'p1')
  expect(r.fail.mock.calls).toEqual([['disk full']])
})

test('with Always update a rename also ends with the app; with Ask nobody would see the question', async () => {
  const r = setup()
  r.typed('n1', 'Old')
  await r.finish()
  expect(renamed).not.toHaveBeenCalled()
  onRename.mockResolvedValue('always')
  renamed.mockResolvedValue({ ask: 0, edits: [edit('n2')] })
  await r.finish()
  expect(renamed.mock.calls).toEqual([['n1', 'Old']])
  expect(r.changed).toHaveBeenCalled()
  // What was pressed before is waited for.
  onRename.mockRejectedValue('no answer')
  const answer = later<Renamed>()
  renamed.mockReturnValue(answer.promise)
  r.typed('n1', 'New')
  void r.left('n1', 'p1')
  let ended = false
  const end = r.finish().then(() => { ended = true })
  await new Promise((f) => setTimeout(f, 20))
  expect(ended).toBe(false)
  answer.answer(asks(0))
  await end
})
