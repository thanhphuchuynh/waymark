import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { FakeWorker } from '../test/fakeWorker'
import { cachedDrawing, clearDrawings, draw } from './diagrams'

beforeEach(() => { FakeWorker.all = []; vi.stubGlobal('Worker', FakeWorker); vi.useFakeTimers() })
afterEach(() => { clearDrawings(); vi.useRealTimers(); vi.unstubAllGlobals() })
const worker = () => FakeWorker.all[FakeWorker.all.length - 1]

test('one worker is used again, one picture at a time', async () => {
  const a = draw('mermaid', 'a'), b = draw('inline', 'b')
  expect(worker().asked).toEqual([{ kind: 'mermaid', source: 'a' }])
  worker().answer()
  expect(worker().asked[1]).toEqual({ kind: 'inline', source: 'b' })
  worker().answer({ html: '<span>b</span>' })
  expect(await a).toMatchObject({ width: 10 })
  expect(await b).toEqual({ html: '<span>b</span>' })
  expect(FakeWorker.all).toHaveLength(1)
})

test('two calls for one source draw once, and the next one has it at once', async () => {
  const a = draw('mermaid', 'a'), b = draw('mermaid', 'a')
  worker().answer()
  expect(await a).toBe(await b)
  expect(await draw('mermaid', 'a')).toBe(await a)
  expect(worker().asked).toHaveLength(1)
})

test('the same formula inline and as a block are two pictures', () => {
  draw('inline', 'x'); draw('block', 'x')
  worker().answer({ html: 'i' })
  expect(cachedDrawing('block', 'x')).toBeUndefined()
  expect(worker().asked).toHaveLength(2)
})

test('after 5 seconds the worker is terminated, and what waits goes to a new one', async () => {
  const slow = draw('block', 'slow'), behind = draw('mermaid', 'behind')
  const first = worker()
  await vi.advanceTimersByTimeAsync(4999)
  expect(first.terminated).toBe(false)
  await vi.advanceTimersByTimeAsync(1)
  expect(first.terminated).toBe(true)
  expect(await slow).toEqual({ error: 'This took too long to draw.' })
  expect(worker()).not.toBe(first)
  expect(worker().asked).toEqual([{ kind: 'mermaid', source: 'behind' }])
  worker().answer()
  expect(await behind).toHaveProperty('svg')
})

test('a worker that dies gives one error and is replaced', async () => {
  const a = draw('mermaid', 'a')
  const first = worker()
  first.onerror!()
  expect(await a).toEqual({ error: 'This could not be drawn.' })
  draw('mermaid', 'b')
  expect(worker()).not.toBe(first)
})

test('clearing while one is drawn terminates the worker and caches nothing', async () => {
  const a = draw('mermaid', 'a'), b = draw('mermaid', 'b')
  const first = worker()
  clearDrawings()
  expect(first.terminated).toBe(true)
  expect(await a).toBeUndefined()
  expect(await b).toBeUndefined()
  first.answer({ svg: '', width: 1, height: 1 }) // too late: thrown away
  expect(cachedDrawing('mermaid', 'a')).toBeUndefined()
  await vi.advanceTimersByTimeAsync(10_000)
  expect(FakeWorker.all).toHaveLength(1)
})

test.each([['mermaid', 200], ['inline', 500]] as const)('at most %s pictures are kept: %i', (kind, max) => {
  for (let i = 0; i <= max; i++) { draw(kind, `${i}`); worker().answer({ html: '' }) }
  expect(cachedDrawing(kind, '0')).toBeUndefined()
  expect(cachedDrawing(kind, '1')).toBeDefined()
  expect(cachedDrawing(kind, `${max}`)).toBeDefined()
})

test('a late word from a stopped worker is not taken for the next picture', async () => {
  draw('mermaid', 'locked')
  const first = worker()
  clearDrawings()
  draw('mermaid', 'other')
  first.answer({ svg: 'locked', width: 1, height: 1 })
  expect(cachedDrawing('mermaid', 'other')).toBeUndefined()
})

test('a time-out and a dead worker are not cached: the next call tries again', async () => {
  draw('mermaid', 'slow')
  await vi.advanceTimersByTimeAsync(5000)
  draw('mermaid', 'dead')
  worker().onerror!()
  expect(cachedDrawing('mermaid', 'slow')).toBeUndefined()
  expect(cachedDrawing('mermaid', 'dead')).toBeUndefined()
})

test("a worker that can't start gives the message, after draw() has returned", async () => {
  vi.stubGlobal('Worker', class { constructor() { throw new Error('blocked') } })
  const all = Array.from({ length: 3000 }, (_, i) => draw('inline', `${i}`))
  for (const one of await Promise.all(all)) expect(one).toEqual({ error: 'This could not be drawn.' })
})
