// @vitest-environment jsdom
import { cleanup, render } from '@solidjs/testing-library'
import { afterEach, expect, test } from 'vitest'
import Preview from './Preview'

afterEach(cleanup)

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

test("an unlocked note's image is left alone", () => {
  const el = img(false)
  expect(fire(el, 'dragstart')).toBe(false)
  expect(fire(el, 'contextmenu')).toBe(false)
})
