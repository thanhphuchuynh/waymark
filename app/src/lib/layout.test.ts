import { expect, test } from 'vitest'
import { fitLayout } from './layout'
import { DEFAULTS, type Layout } from './settings'

const at = (width: number, panes: 1 | 2, l: Partial<Layout> = {}, asked?: 'info') =>
  fitLayout(width, { ...DEFAULTS.layout, ...l }, panes, asked)

test.each<[number, 1 | 2, Partial<Layout>, 'info' | undefined, number | null, number | null]>([
  [1400, 1, {}, undefined, 260, 232],
  [900, 1, {}, undefined, 260, 232],
  [1100, 1, { sidebarWidth: 480, infoWidth: 400 }, undefined, 480, 256],
  [1044, 2, {}, undefined, 180, 180],
  [900, 2, {}, undefined, 216, null],
  [900, 2, {}, 'info', null, 216],
  [800, 2, {}, undefined, null, null],
  [1400, 1, { sidebarHidden: true }, undefined, null, 232],
])('%i px, %i panes, %o, asked %s', (width, panes, l, asked, sidebar, info) => {
  expect(at(width, panes, l, asked)).toMatchObject({ sidebar, info })
})

test('the split keeps both panes at 320', () => {
  const fit = at(1400, 2, { split: 0.9 })
  expect((1 - fit.split) * fit.area).toBeCloseTo(320)
  expect(at(900, 2).split).toBe(0.5)
})

test('no panel goes under 180 and no pane under 320', () => {
  for (let width = 684; width <= 2000; width++) {
    for (const split of [0.01, 0.5, 0.99]) {
      const { sidebar, info, area, split: s } = at(width, 2, { split })
      for (const panel of [sidebar, info]) if (panel !== null) expect(panel).toBeGreaterThanOrEqual(180)
      expect(Math.min(s, 1 - s) * area).toBeGreaterThanOrEqual(319.999)
    }
  }
})

test('dragging to a maximum hides nothing', () => {
  for (let width = 684; width <= 2000; width++) {
    for (const panes of [1, 2] as const) {
      const fit = at(width, panes)
      const shown = (f: typeof fit) => [f.sidebar !== null, f.info !== null]
      if (fit.sidebar !== null) {
        const wide = at(width, panes, { sidebarWidth: fit.sidebarMax })
        expect(shown(wide)).toEqual(shown(fit))
        expect(wide.sidebar).toBe(fit.sidebarMax)
      }
      if (fit.info !== null) {
        const wide = at(width, panes, { infoWidth: fit.infoMax }, 'info')
        expect(shown(wide)).toEqual(shown(fit))
        expect(wide.info).toBe(fit.infoMax)
      }
    }
  }
})
