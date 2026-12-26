// Every keyboard shortcut, once. The key handler, the palette and each label that names a key read this table.

export type ShortcutId = 'palette' | 'newNote' | 'today' | 'closeTab' | 'save' | 'remind' | 'due' | 'split' | 'toggleSidebar' | 'toggleInfo' | 'prevTab' | 'nextTab' | 'focusPane1' | 'focusPane2' | 'togglePreview' | 'settings' | 'shortcuts'
export type Shortcut = {
  /** Left out for the editor's own keys: they are only shown. */
  id?: ShortcutId
  /** Written `Mod-Shift-Alt-x`. Mod is Ctrl or ⌘. */
  keys: string[]
  label: string
  group: 'General' | 'Notes' | 'Panes and layout' | 'Editor'
  /** Those of `keys` that Vim uses itself. */
  vim?: string[]
  /** Needs an open note. */
  note?: true
}

/** In the palette's order. */
export const SHORTCUTS: Shortcut[] = [
  { id: 'palette', keys: ['Mod-k', 'Mod-p'], label: 'Open the palette', group: 'General', vim: ['Mod-p'] },
  { id: 'newNote', keys: ['Mod-n'], label: 'New note', group: 'Notes', vim: ['Mod-n'] },
  { id: 'today', keys: ['Mod-Shift-d'], label: "Today's Note", group: 'Notes' },
  { id: 'closeTab', keys: ['Mod-w'], label: 'Close tab', group: 'Notes', vim: ['Mod-w'], note: true },
  { id: 'save', keys: ['Mod-s'], label: 'Save now', group: 'Notes', note: true },
  { id: 'remind', keys: ['Mod-Shift-r'], label: 'Remind Me…', group: 'Notes', note: true },
  { id: 'due', keys: ['Mod-Shift-Alt-d'], label: 'Due Date…', group: 'Notes', note: true },
  { id: 'split', keys: ['Mod-\\'], label: 'Split / unsplit', group: 'Panes and layout' },
  { id: 'toggleSidebar', keys: ['Mod-b'], label: 'Show / hide sidebar', group: 'Panes and layout', vim: ['Mod-b'] },
  { id: 'toggleInfo', keys: ['Mod-Alt-i'], label: 'Show / hide info panel', group: 'Panes and layout' },
  { id: 'prevTab', keys: ['Mod-['], label: 'Previous tab', group: 'Panes and layout', vim: ['Mod-['] },
  { id: 'nextTab', keys: ['Mod-]'], label: 'Next tab', group: 'Panes and layout' },
  { id: 'focusPane1', keys: ['Mod-1'], label: 'Focus left pane', group: 'Panes and layout' },
  { id: 'focusPane2', keys: ['Mod-2'], label: 'Focus right pane', group: 'Panes and layout' },
  { id: 'togglePreview', keys: ['Mod-e'], label: 'Source / preview', group: 'Panes and layout', vim: ['Mod-e'], note: true },
  { id: 'settings', keys: ['Mod-,'], label: 'Settings', group: 'General' },
  { id: 'shortcuts', keys: ['Mod-/'], label: 'Keyboard shortcuts', group: 'General' },
  { keys: ['Tab'], label: 'Indent, or next table cell', group: 'Editor' },
  { keys: ['Shift-Tab'], label: 'Outdent, or previous table cell', group: 'Editor' },
  { keys: ['Enter', 'Shift-Enter'], label: 'New row (in a table)', group: 'Editor' },
  { keys: ['Alt-Enter'], label: 'Line break (in a table)', group: 'Editor' },
  { keys: ['Esc, then Tab'], label: 'Leave the editor (within 2 seconds)', group: 'Editor' },
  { keys: ['Mod-f'], label: 'Find', group: 'Editor', vim: ['Mod-f'] },
  { keys: ['Mod-d'], label: 'Select the next match', group: 'Editor', vim: ['Mod-d'] },
  { keys: ['Mod-click'], label: 'Add a cursor', group: 'Editor' },
  { keys: ['Mod-z'], label: 'Undo', group: 'Editor' },
  { keys: ['Mod-y'], label: 'Redo', group: 'Editor', vim: ['Mod-y'] },
]

const split = (keys: string) => {
  const mods = keys.split('-')
  return { key: mods.pop()!, mods }
}

/** `Mod-Shift-Alt-d` as Ctrl+Shift+Alt+D, or ⇧⌥⌘D on a Mac. */
export const formatKeys = (keys: string, mac = /Mac/.test(navigator.platform)) => {
  const { key, mods } = split(keys)
  const name = key.length === 1 ? key.toUpperCase() : key
  if (mac) return [['Shift', '⇧'], ['Alt', '⌥'], ['Mod', '⌘']].map(([mod, sign]) => (mods.includes(mod) ? sign : '')).join('') + name
  return [...mods.map((mod) => (mod === 'Mod' ? 'Ctrl' : mod)), name].join('+')
}

/** The shortcut's first key, as this system writes it. */
export const keysOf = (id: ShortcutId) => formatKeys(SHORTCUTS.find((s) => s.id === id)!.keys[0])

const fits = (keys: string, e: KeyboardEvent) => {
  const { key, mods } = split(keys)
  if (mods.includes('Alt') !== e.altKey) return false
  // A sign is what it types: `/` is Shift+7 on a German keyboard.
  if (!/[a-z\d]/.test(key)) return e.key === key
  if (mods.includes('Shift') !== e.shiftKey) return false
  // By place, because a French keyboard types digits with Shift.
  if (/\d/.test(key)) return e.code === `Digit${key}`
  // By place where the keyboard has other letters, or Option turned it into a sign.
  return /^[ -~]$/.test(e.key) ? e.key.toLowerCase() === key : e.code === `Key${key.toUpperCase()}`
}

/** What a key press asks for. `vim`: Vim uses this key too. */
export function matchShortcut(e: KeyboardEvent): { id: ShortcutId; vim: boolean } | undefined {
  // An input method has used this key. Not `isComposing`: in the middle of a word it leaves some to us.
  if (e.keyCode === 229) return
  // Exactly one of Ctrl and ⌘. AltGr types letters and signs, and some systems report it as Ctrl+Alt.
  if (e.ctrlKey === e.metaKey || e.getModifierState('AltGraph')) return
  for (const { id, keys, vim } of SHORTCUTS) {
    const key = id && keys.find((k) => fits(k, e))
    if (key) return { id, vim: !!vim?.includes(key) }
  }
}
