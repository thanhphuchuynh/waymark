import { Decoration, MatchDecorator, ViewPlugin, type ViewUpdate } from '@codemirror/view'
import type { NoteSummary } from '../api'

const name = (n: NoteSummary) => n.meta.title || 'Untitled'

/** Templates stay out of every list and count of notes; they have their own, by title. */
export function splitTemplates(all: NoteSummary[]): { notes: NoteSummary[]; templates: NoteSummary[] } {
  const templates = all.filter((n) => n.meta.template)
  templates.sort((a, b) => name(a).localeCompare(name(b), undefined, { sensitivity: 'accent' }) || (a.meta.id < b.meta.id ? -1 : 1))
  return { notes: all.filter((n) => !n.meta.template), templates }
}

const chip = new MatchDecorator({ regexp: /\{\{(title|date|time|cursor)\}\}/g, decoration: Decoration.mark({ class: 'cm-placeholder' }) })

/** A template's four placeholders, shown as chips. The text stays ordinary characters. */
export const placeholderChips = ViewPlugin.define(
  (view) => {
    const plugin = {
      chips: chip.createDeco(view),
      update(u: ViewUpdate) { plugin.chips = chip.updateDeco(u, plugin.chips) },
    }
    return plugin
  },
  { decorations: (p) => p.chips },
)
