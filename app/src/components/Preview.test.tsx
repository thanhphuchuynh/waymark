// @vitest-environment jsdom
// @ts-expect-error type error without @types/node package
import { readFileSync } from 'node:fs'
import { cleanup, render } from '@solidjs/testing-library'
import { batch, createSignal } from 'solid-js'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { clearDrawings, draw } from '../lib/diagrams'
import { FakeWorker } from '../test/fakeWorker'
import Preview from './Preview'

vi.mock('../lib/diagrams', { spy: true })

beforeEach(() => { FakeWorker.all = []; vi.stubGlobal('Worker', FakeWorker) })
afterEach(() => { cleanup(); clearDrawings(); vi.useRealTimers(); vi.unstubAllGlobals() })

const img = (locked: boolean) => {
  const { container } = render(() => <Preview source="![cat](wm-img://abc)" locked={locked} onWikilink={() => {}} />)
  return container.querySelector('img')!
}
const fire = (el: Element, type: string) => !el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true }))

test("a locked note's image can't be dragged out or saved from the menu", () => {
  const el = img(true)
  expect(fire(el, 'dragstart')).toBe(true)
  expect(fire(el, 'contextmenu')).toBe(true)
  expect(el.closest('.preview')!.classList.contains('locked')).toBe(true)
})

test('a large image is not wider than the preview, and keeps its shape', () => {
  const style = document.head.appendChild(Object.assign(document.createElement('style'), { textContent: readFileSync('src/theme.css', 'utf8') }))
  try {
    const { container } = render(() => <Preview source={'![a](wm-img://abc)\n\n<img src="wm-img://abc" width="3000" height="2000">'} locked={false} onWikilink={() => {}} />)
    const [plain, sized] = [...container.querySelectorAll('img')].map((el) => getComputedStyle(el))
    expect([plain.maxWidth, sized.maxWidth, sized.height]).toEqual(['100%', '100%', 'auto'])
  } finally { style.remove() }
})

test("an unlocked note's image is left alone", () => {
  const el = img(false)
  expect(fire(el, 'dragstart')).toBe(false)
  expect(fire(el, 'contextmenu')).toBe(false)
})

const fence = (s: string) => '```mermaid\n' + s + '\n```'
const open = (first: string) => {
  vi.useFakeTimers()
  const [source, setSource] = createSignal(first)
  const [noteId, setNoteId] = createSignal('a')
  const { container } = render(() => <Preview source={source()} noteId={noteId()} onWikilink={() => {}} />)
  return { container, setSource, setNoteId }
}
const asked = () => FakeWorker.all.flatMap((w) => w.asked.map((a) => a.source))
const answer = async (data?: unknown) => { FakeWorker.all[FakeWorker.all.length - 1].answer(data); await vi.advanceTimersByTimeAsync(50) }
const picture = (c: HTMLElement) => decodeURIComponent(c.querySelector('img.diagram')?.getAttribute('src') ?? '')

test('typing around a diagram never asks for it again', async () => {
  const { container, setSource } = open(fence('pie'))
  expect(asked()).toEqual(['pie']) // a note that opens is drawn at once
  await answer()
  for (const text of ['a', 'ab', 'abc']) setSource(`${text}\n\n${fence('pie')}`)
  expect(picture(container)).toContain('pie')
  await vi.advanceTimersByTimeAsync(2000)
  expect(asked()).toEqual(['pie'])
})

test('typing in a diagram asks once, 600 ms after the last change, and keeps the last picture', async () => {
  const { container, setSource } = open(fence('one'))
  await answer()
  setSource(fence('two'))
  await vi.advanceTimersByTimeAsync(599)
  setSource(fence('three'))
  await vi.advanceTimersByTimeAsync(599)
  expect(asked()).toEqual(['one'])
  expect(picture(container)).toContain('one')
  await vi.advanceTimersByTimeAsync(1)
  expect(asked()).toEqual(['one', 'three'])
  expect(picture(container)).toContain('one')
  await answer()
  expect(picture(container)).toContain('three')
})

test("another note never shows the last note's picture, and is drawn at once", async () => {
  const { container, setSource, setNoteId } = open(fence('secret'))
  await answer()
  batch(() => { setNoteId('b'); setSource(fence('other')) })
  await vi.advanceTimersByTimeAsync(0)
  expect(picture(container)).not.toContain('secret')
  expect(asked()).toEqual(['secret', 'other'])
})

test('more pictures than the cache holds are each drawn once', async () => {
  const { container } = open(Array.from({ length: 201 }, (_, i) => fence(`d${i}`)).join('\n\n'))
  for (let i = 0; i < 201; i++) FakeWorker.all[0].answer()
  await vi.advanceTimersByTimeAsync(2000)
  expect(asked()).toHaveLength(201)
  expect(container.querySelectorAll('img.diagram')).toHaveLength(201)
})

test("pictures cleared for another note's lock are asked for again", async () => {
  open(fence('pie'))
  clearDrawings()
  await vi.advanceTimersByTimeAsync(0)
  expect(asked()).toEqual(['pie', 'pie'])
})

test('a formula is drawn in the worker and put in its place', async () => {
  const { container } = open('so $x$ is')
  expect(container.querySelector('.math')!.textContent).toBe('$x$')
  await answer({ html: '<span class="katex">x</span>' })
  expect(container.querySelector('.math .katex')).toBeTruthy()
})

test("a locked note's diagram can't be dragged out and has no menu", async () => {
  vi.useFakeTimers()
  const { container } = render(() => <Preview source={fence('pie')} locked onWikilink={() => {}} />)
  await answer()
  const img = container.querySelector('img.diagram')!
  expect(fire(img, 'dragstart')).toBe(true)
  expect(fire(img, 'contextmenu')).toBe(true)
})

test('each clear asks once for what was waiting, however much that was', async () => {
  open(Array.from({ length: 20 }, (_, i) => `$x_${i}$`).join(' '))
  for (let clear = 0; clear < 2; clear++) {
    vi.mocked(draw).mockClear()
    clearDrawings()
    await vi.advanceTimersByTimeAsync(0)
    expect(vi.mocked(draw).mock.calls.length).toBe(20)
  }
})

test('a worker that cannot start shows the message, and typing goes on', async () => {
  vi.stubGlobal('Worker', class { constructor() { throw new Error('blocked') } })
  const { container, setSource } = open(fence('pie'))
  await vi.advanceTimersByTimeAsync(100)
  expect(container.querySelector('.draw-error')!.textContent).toBe('This could not be drawn.')
  setSource('text')
  expect(container.textContent).toContain('text')
})

test('drawn formulas stay in place while typing, also one that timed out', async () => {
  const { container, setSource } = open('$slow$ and $x$')
  await vi.advanceTimersByTimeAsync(5000)
  await answer({ html: '<span class="katex">x</span>' })
  for (const text of ['a', 'ab']) {
    setSource(`${text} $slow$ and $x$`)
    expect(container.querySelector('.math .katex')).toBeTruthy()
    expect(container.querySelector('.math-error')).toBeTruthy()
  }
  await vi.advanceTimersByTimeAsync(600)
  expect(asked()).toEqual(['slow', 'x'])
})
