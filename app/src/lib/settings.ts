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
const [settingsNotice, setNotice] = createSignal('')
export { settings, settingsNotice }
export const dismissNotice = () => setNotice('')
const FAILED = "Couldn't save your settings"

const show = (next: Settings) => {
  setSettings(next)
  document.documentElement.style.setProperty('--accent', ACCENTS[next.appearance.accent])
}

/** Shows the change and writes it; false when the file couldn't be written. */
const save = (patch: SettingsPatch) => {
  const now = settings()
  show({
    ...now,
    ...(patch.editor && { editor: { ...now.editor, ...patch.editor } }),
    ...(patch.appearance && { appearance: { ...now.appearance, ...patch.appearance } }),
    ...(patch.layout && { layout: { ...now.layout, ...patch.layout } }),
  })
  // The answer carries no values, so a late one can't undo a newer change.
  return api.settingsSet(patch).then(
    (notice) => {
      if (notice) setNotice(notice)
      else if (settingsNotice().startsWith(FAILED)) setNotice('')
      // A choice of Vim that is in the file beats the old one, also when moving that one failed.
      if (patch.editor?.vim !== undefined) localStorage.removeItem('waymark.vim')
      return true
    },
    (e) => { setNotice(`${FAILED}: ${e}. They last until you close Waymark.`); return false },
  )
}

export const updateSettings = (patch: SettingsPatch): Promise<void> => save(patch).then(() => {})

export async function loadSettings(): Promise<void> {
  try {
    const { settings: saved, notice } = await api.settingsGet()
    show(saved)
    setNotice(notice ?? '')
  } catch { return show(DEFAULTS) } // the window opens all the same
  // The Vim choice used to live in the web view; it moves to the file once.
  if (localStorage.getItem('waymark.vim') === '1') await save({ editor: { vim: true } })
  else localStorage.removeItem('waymark.vim')
}
