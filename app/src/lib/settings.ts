// What this computer remembers in settings.json. Rust owns the file; this is the copy the window shows.
import { createSignal } from 'solid-js'
import { api } from '../api'

export type LineWidth = 'narrow' | 'wide' | 'full'
export type Accent = 'amber' | 'teal' | 'blue' | 'coral'
export type EditorSettings = { fontSize: number; lineWidth: LineWidth; tabSize: 2 | 4; useSpaces: boolean; lineNumbers: boolean; spellCheck: boolean; vim: boolean }
export type Layout = { sidebarWidth: number; infoWidth: number; split: number; sidebarHidden: boolean; infoHidden: boolean }
export type Settings = { version: number; editor: EditorSettings; appearance: { accent: Accent }; layout: Layout }
export type SettingsPatch = { editor?: Partial<EditorSettings>; appearance?: Partial<Settings['appearance']>; layout?: Partial<Layout> }

export const DEFAULTS: Settings = {
  version: 1,
  editor: { fontSize: 13, lineWidth: 'wide', tabSize: 2, useSpaces: true, lineNumbers: false, spellCheck: false, vim: false },
  appearance: { accent: 'amber' },
  layout: { sidebarWidth: 260, infoWidth: 232, split: 0.5, sidebarHidden: false, infoHidden: false },
}
export const ACCENTS: Record<Accent, string> = { amber: '#f2a93b', teal: '#5fc4a6', blue: '#7aa7ff', coral: '#e07a5f' }

const [settings, setSettings] = createSignal(DEFAULTS)
export { settings }
// Two, so that a failed save doesn't hide the broken file, nor a good one take that back.
const [broken, setBroken] = createSignal('')
const [failed, setFailed] = createSignal('')
export const settingsNotice = () => [broken(), failed()].filter(Boolean).join(' ')
export const dismissNotice = () => { setBroken(''); setFailed('') }

const show = (next: Settings) => {
  setSettings(next)
  document.documentElement.style.setProperty('--accent', ACCENTS[next.appearance.accent])
}

// Keys whose write failed, as `section.key`. They go again with the next change, with the value shown now.
const unsaved = new Set<string>()

/** Shows the change and writes it; false when the file couldn't be written. */
const save = (patch: SettingsPatch) => {
  const now = settings()
  const next = {
    ...now,
    ...(patch.editor && { editor: { ...now.editor, ...patch.editor } }),
    ...(patch.appearance && { appearance: { ...now.appearance, ...patch.appearance } }),
    ...(patch.layout && { layout: { ...now.layout, ...patch.layout } }),
  }
  show(next)
  const keys = [...unsaved, ...Object.entries(patch).flatMap(([section, values]) => Object.keys(values).map((key) => `${section}.${key}`))]
  const send: Record<string, Record<string, unknown>> = {}
  for (const name of keys) {
    const [section, key] = name.split('.')
    ;(send[section] ??= {})[key] = (next as any)[section][key]
  }
  // The answer carries no values, so a late one can't undo a newer change.
  return api.settingsSet(send as SettingsPatch).then(
    (notice) => {
      keys.forEach((k) => unsaved.delete(k))
      if (notice) setBroken(notice)
      if (!unsaved.size) setFailed('')
      // A choice of Vim that is in the file beats the old one, also when moving that one failed.
      if (send.editor?.vim !== undefined) localStorage.removeItem('waymark.vim')
      return true
    },
    (e) => {
      keys.forEach((k) => unsaved.add(k))
      setFailed(`Couldn't save your settings: ${e}. They last until you close Waymark.`)
      return false
    },
  )
}

export const updateSettings = (patch: SettingsPatch): Promise<void> => save(patch).then(() => {})

export async function loadSettings(): Promise<void> {
  unsaved.clear()
  try {
    const { settings: saved, notice } = await api.settingsGet()
    show(saved)
    setBroken(notice ?? '')
    setFailed('')
  } catch { return show(DEFAULTS) } // the window opens all the same
  // The Vim choice used to live in the web view; it moves to the file once.
  if (localStorage.getItem('waymark.vim') === '1') await save({ editor: { vim: true } })
  else localStorage.removeItem('waymark.vim')
}
