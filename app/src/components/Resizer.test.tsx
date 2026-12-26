// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@solidjs/testing-library'
import { createSignal, Show } from 'solid-js'
import { afterEach, expect, test, vi } from 'vitest'
import Resizer from './Resizer'

afterEach(cleanup)

const setup = (grows: 'right' | 'left' = 'right', start = 260) => {
  const onChange = vi.fn(), onCommit = vi.fn(), onReset = vi.fn()
  const [value, setValue] = createSignal(start)
  const [shown, setShown] = createSignal(true)
  render(() => (
    <Show when={shown()}><Resizer label="Sidebar width" value={value()} min={180} max={480} text={`${value()} px`} grows={grows}
      onChange={(px) => { onChange(px); setValue(px) }} onCommit={onCommit} onReset={onReset} /></Show>
  ))
  const el = screen.getByRole('separator', { name: 'Sidebar width' })
  const down = () => fireEvent.pointerDown(el, { pointerId: 1, clientX: 300, buttons: 1 })
  const move = (clientX: number, buttons = 1) => fireEvent.pointerMove(el, { pointerId: 1, clientX, buttons })
  const up = () => fireEvent.pointerUp(el, { pointerId: 1 })
  return { el, setShown, down, move, up, onChange, onCommit, onReset }
}

test('is a named separator', () => {
  const { el } = setup()
  const attrs = { 'aria-orientation': 'vertical', 'aria-valuenow': '260', 'aria-valuemin': '180', 'aria-valuemax': '480', 'aria-valuetext': '260 px', tabindex: '0' }
  for (const [name, value] of Object.entries(attrs)) expect(el.getAttribute(name)).toBe(value)
  expect(fireEvent.mouseDown(el)).toBe(false) // the caret stays in the editor
})

test.each<['right' | 'left', number, number]>([['right', 300, 360], ['left', 220, 180]])(
  'a drag follows the pointer and is saved once, growing %s', (grows, first, second) => {
    const { down, move, up, onChange, onCommit } = setup(grows)
    down()
    move(340)
    move(400)
    expect(onCommit).not.toHaveBeenCalled()
    up()
    expect(onChange.mock.calls).toEqual([[first], [second]])
    expect(onCommit).toHaveBeenCalledTimes(1)
  })

test('a click that moves nothing saves nothing', () => {
  const { down, up, onCommit } = setup()
  down()
  up()
  expect(onCommit).not.toHaveBeenCalled()
})

test('a drag that ends outside the window stops there', () => {
  for (const end of ['lostPointerCapture', 'pointerCancel'] as const) {
    const { el, down, move, onChange, onCommit } = setup()
    down()
    move(-50)
    expect(onChange).toHaveBeenLastCalledWith(180)
    fireEvent[end](el, { pointerId: 1 })
    move(400)
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onCommit).toHaveBeenCalledTimes(1)
    cleanup()
  }
  const { down, move, onChange, onCommit } = setup()
  down()
  move(340)
  move(360, 0)
  move(400)
  expect(onChange).toHaveBeenCalledTimes(1)
  expect(onCommit).toHaveBeenCalledTimes(1)
})

test('arrow keys move it 16 px', () => {
  const { el, onChange, onCommit } = setup()
  for (let i = 0; i < 3; i++) fireEvent.keyDown(el, { key: 'ArrowRight' })
  expect(onChange.mock.calls).toEqual([[276], [292], [308]])
  expect(onCommit).not.toHaveBeenCalled()
  fireEvent.keyUp(el, { key: 'ArrowRight' })
  expect(onCommit).toHaveBeenCalledTimes(1)

  fireEvent.keyDown(el, { key: 'ArrowLeft' })
  expect(onChange).toHaveBeenLastCalledWith(292)
  fireEvent.blur(el)
  fireEvent.keyUp(el, { key: 'ArrowLeft' })
  expect(onCommit).toHaveBeenCalledTimes(2)

  fireEvent.keyDown(el, { key: 'ArrowLeft', altKey: true })
  expect(onChange).toHaveBeenCalledTimes(4)
})

test('double-click and Enter reset', () => {
  const { el, onReset } = setup()
  fireEvent.dblClick(el)
  fireEvent.keyDown(el, { key: 'Enter' })
  expect(onReset).toHaveBeenCalledTimes(2)
})

test('at a limit nothing moves and nothing is saved', () => {
  const { el, down, move, up, onChange, onCommit } = setup('right', 480)
  down()
  move(360)
  move(300)
  up()
  fireEvent.keyDown(el, { key: 'ArrowRight' })
  fireEvent.keyUp(el, { key: 'ArrowRight' })
  expect(onChange).not.toHaveBeenCalled()
  expect(onCommit).not.toHaveBeenCalled()
})

test('a drag back to where it began keeps its last step', () => {
  const { down, move, up, onChange, onCommit } = setup()
  down()
  move(340)
  move(300)
  up()
  expect(onChange.mock.calls).toEqual([[300], [260]])
  expect(onCommit).toHaveBeenCalledTimes(1)
})

test('a drag cut off by the handle going away is saved', () => {
  const { setShown, down, move, onCommit } = setup()
  down()
  move(340)
  setShown(false)
  expect(onCommit).toHaveBeenCalledTimes(1)
})

test('only the pointer that began the drag moves or ends it', () => {
  const { el, down, move, up, onChange, onCommit } = setup()
  down()
  move(340)
  // jsdom only captures pointer 1; a second one must not get that far.
  fireEvent.pointerDown(el, { pointerId: 2, clientX: 900, buttons: 1 })
  fireEvent.pointerMove(el, { pointerId: 2, clientX: 950, buttons: 1 })
  for (const end of ['pointerUp', 'pointerCancel', 'lostPointerCapture'] as const) fireEvent[end](el, { pointerId: 2 })
  expect(onCommit).not.toHaveBeenCalled()
  move(350)
  up()
  expect(onChange.mock.calls).toEqual([[300], [310]])
  expect(onCommit).toHaveBeenCalledTimes(1)
})

test('a key released during a drag leaves it going; a held Enter resets once', () => {
  const { el, down, move, onChange, onReset } = setup()
  down()
  fireEvent.keyUp(el, { key: 'Shift' })
  move(340)
  expect(onChange).toHaveBeenCalledTimes(1)
  fireEvent.keyDown(el, { key: 'Enter', repeat: true })
  expect(onReset).not.toHaveBeenCalled()
})
