// How wide the side panels and panes are in a window of a given width. Saved widths are only wishes.
import type { Layout } from './settings'

export type Panel = 'sidebar' | 'info'
export type Fit = { sidebar: number | null; info: number | null; split: number; area: number; sidebarMax: number; infoMax: number } // null: not shown

const RAIL = 44
export const PANE_MIN = 320
export const PANEL_MIN = 180

/** `asked` is the panel last asked for: when there isn't room for both, the other one gives way.
 *  `sidebarMax` and `infoMax` hold only when `asked` is that panel (unset counts as the sidebar). */
export function fitLayout(width: number, l: Layout, panes: 1 | 2, asked?: Panel): Fit {
  const room = width - RAIL - PANE_MIN * panes
  const fit = { sidebar: l.sidebarHidden ? null : l.sidebarWidth, info: l.infoHidden ? null : l.infoWidth }
  const [first, second]: Panel[] = asked === 'info' ? ['sidebar', 'info'] : ['info', 'sidebar']
  const alone = (px: number | null) => (px === null || room < PANEL_MIN ? null : Math.min(px, room))

  if (fit.sidebar === null || fit.info === null) {
    fit.sidebar = alone(fit.sidebar)
    fit.info = alone(fit.info)
  } else if (room < 2 * PANEL_MIN) {
    fit[first] = null
    fit[second] = alone(fit[second])
  } else if (fit.sidebar + fit.info > room) {
    fit[first] = Math.max(PANEL_MIN, room - fit[second]!)
    fit[second] = Math.min(fit[second]!, room - fit[first]!)
  }

  const area = width - RAIL - (fit.sidebar ?? 0) - (fit.info ?? 0)
  const edge = PANE_MIN / area // the least share a pane may have
  return {
    ...fit,
    area,
    split: area < 2 * PANE_MIN ? 0.5 : Math.min(Math.max(l.split, edge), 1 - edge),
    sidebarMax: Math.min(480, room - (fit.info === null ? 0 : PANEL_MIN)),
    infoMax: Math.min(400, room - (fit.sidebar === null ? 0 : PANEL_MIN)),
  }
}
