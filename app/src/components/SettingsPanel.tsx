import { getVersion } from '@tauri-apps/api/app'
import { createEffect, createResource, createSignal, For, type JSX, Match, onCleanup, onMount, Show, Switch } from 'solid-js'
import { api, type NoteSummary, type OnRename } from '../api'
import { type Accent, ACCENTS, dismissNotice, type LineWidth, settings, settingsNotice, updateSettings } from '../lib/settings'
import { AgentsSwitch, LockSection } from './PrivacyPanel'
import { Btn, Message } from './ServerSync'
import { ShortcutsList } from './ShortcutsPanel'
import { type Block, ExportSection, SyncSection } from './SyncPanel'

export type Section = 'general' | 'editor' | 'keyboard' | 'sync' | 'agents' | 'export' | 'about'
/** Each with its icon's path. */
const SECTIONS: [Section, string, string][] = [
  ['general', 'General', 'M12 3a9 9 0 1 0 0 18c1 0 2-1 1-2s0-3 2-3h2a4 4 0 0 0 4-4 9 9 0 0 0-9-9z'],
  ['editor', 'Editor', 'M4 20h4L19 9l-4-4L4 16zM14 6l4 4'],
  ['keyboard', 'Keyboard', 'M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M8 14h8'],
  ['sync', 'Sync', 'M20 12a8 8 0 0 1-14.3 4.9M4 12a8 8 0 0 1 14.3-4.9M18 3v4.5h-4.5M6 21v-4.5h4.5'],
  ['agents', 'Agents', 'M12 3v3M6 8h12v10H6zM9 12h.01M15 12h.01M9 16h6'],
  ['export', 'Export', 'M12 3v12M7 10l5 5 5-5M4 21h16'],
  ['about', 'About', 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01'],
]
const ACCENT_NAMES: [Accent, string][] = [['amber', 'Amber'], ['teal', 'Teal'], ['blue', 'Blue'], ['coral', 'Coral']]
const REPO = 'https://github.com/thanhphuchuynh/waymark'
const CLAUDE_CODE = 'claude mcp add waymark -- waymark-mcp'
const MCP_CLIENT = JSON.stringify({ mcpServers: { waymark: { command: 'waymark-mcp' } } }, null, 2)

const heading = { margin: 0, 'font-size': '14px' } as const
const muted = { margin: 0, color: 'var(--muted)' } as const

/** One setting: its name and a hint on the left, the control (with `id`) on the right. */
const Row = (p: { id: string; label: string; hint?: string; children: JSX.Element }) => (
  <div style={{ 'min-height': '48px', padding: '4px 0', display: 'flex', 'align-items': 'center', gap: '20px', 'border-bottom': '1px solid var(--line)' }}>
    <div style={{ flex: 1 }}>
      <label for={p.id} style={{ color: 'var(--text-strong)' }}>{p.label}</label>
      <Show when={p.hint}><div id={`${p.id}-hint`} style={{ ...muted, 'font-size': '12px' }}>{p.hint}</div></Show>
    </div>
    {p.children}
  </div>
)

const Check = (p: { flag: 'useSpaces' | 'lineNumbers' | 'spellCheck' | 'vim'; label: string; hint?: string; disabled?: boolean }) => (
  <Row id={p.flag} label={p.label} hint={p.hint}>
    <input type="checkbox" id={p.flag} aria-describedby={p.hint && `${p.flag}-hint`} disabled={p.disabled}
      checked={!p.disabled && settings().editor[p.flag]} onChange={(e) => updateSettings({ editor: { [p.flag]: e.currentTarget.checked } })} />
  </Row>
)

/** Kept in the vault, unlike the rows above it. */
function OnRenamePicker() {
  const [error, setError] = createSignal('')
  const fail = (e: unknown) => { setError(String(e)); return undefined }
  const [on, { refetch }] = createResource(() => api.onRename().catch(fail))
  const save = (select: HTMLSelectElement) => {
    setError('')
    api.setOnRename(select.value as OnRename).catch(fail).then(refetch).then(() => { select.value = on() ?? 'ask' })
  }
  return (
    <>
      <Row id="onRename" label="When renaming a note" hint="Changes [[links]] to it in your other notes. Locked notes stay as they are.">
        <select id="onRename" aria-describedby="onRename-hint" class="field" value={on() ?? 'ask'} onChange={(e) => save(e.currentTarget)}>
          <option value="ask">Ask</option><option value="always">Always update</option><option value="never">Never</option>
        </select>
      </Row>
      <Message error text={error()} />
    </>
  )
}

function EditorSection() {
  // On leaving the field, on Enter and on each step of the arrows, never while typing: each save writes the file.
  const saveSize = (e: { currentTarget: HTMLInputElement }) => {
    const input = e.currentTarget
    const size = input.valueAsNumber
    // Outside the limits the file would take the default without a word, so the last size stays.
    if (input.value && input.validity.valid && size !== settings().editor.fontSize) updateSettings({ editor: { fontSize: size } })
    input.value = String(settings().editor.fontSize)
  }
  // WebKitGTK starts with spell checking off, and nothing here can turn it on.
  const linux = navigator.platform.includes('Linux')
  return (
    <div>
      <Row id="fontSize" label="Font size" hint="From 11 to 20.">
        <input type="number" id="fontSize" aria-describedby="fontSize-hint" class="field" min="11" max="20" step="1" style={{ width: '64px' }}
          value={settings().editor.fontSize} onChange={saveSize} onBlur={saveSize} />
      </Row>
      <Row id="lineWidth" label="Line width">
        <select id="lineWidth" class="field" value={settings().editor.lineWidth} onChange={(e) => updateSettings({ editor: { lineWidth: e.currentTarget.value as LineWidth } })}>
          <option value="narrow">Narrow</option><option value="wide">Wide</option><option value="full">Full</option>
        </select>
      </Row>
      <Row id="tabSize" label="Tab size">
        <select id="tabSize" class="field" value={settings().editor.tabSize} onChange={(e) => updateSettings({ editor: { tabSize: e.currentTarget.value === '4' ? 4 : 2 } })}>
          <option value="2">2</option><option value="4">4</option>
        </select>
      </Row>
      <Check flag="useSpaces" label="Use spaces" />
      <Check flag="lineNumbers" label="Line numbers" />
      <Check flag="spellCheck" label="Check spelling while typing" disabled={linux} hint={linux ? 'Not available on Linux' : undefined} />
      <Check flag="vim" label="Vim mode" hint="Esc then Tab still leaves the editor. See Keyboard for Vim help." />
      <OnRenamePicker />
    </div>
  )
}

const AccentPicker = () => (
  <fieldset style={{ margin: 0, padding: 0, border: 0 }}>
    <legend style={{ padding: 0, 'margin-bottom': '10px', 'font-size': '14px', 'font-weight': 700 }}>Accent colour</legend>
    <div style={{ display: 'flex', gap: '20px' }}>
      <For each={ACCENT_NAMES}>{([accent, name]) => (
        <label style={{ display: 'flex', 'align-items': 'center', gap: '6px' }}>
          <input type="radio" name="accent" checked={settings().appearance.accent === accent} onChange={() => updateSettings({ appearance: { accent } })} />
          <span aria-hidden="true" style={{ width: '14px', height: '14px', 'border-radius': '50%', background: ACCENTS[accent] }} />
          {name}
        </label>
      )}</For>
    </div>
  </fieldset>
)

type Daily = {
  templates: NoteSummary[]
  /** The daily note template's id, as chosen, also when it is no longer a template. */
  dailyTemplate: string | null
  onDailyTemplate: (id: string | null) => void
}
function DailyPicker(p: Daily) {
  const missing = () => !!p.dailyTemplate && !p.templates.some((n) => n.meta.id === p.dailyTemplate)
  return (
    <Row id="daily" label="Daily note template" hint="Used by Today's Note. It follows you to your other devices.">
      {/* Set again after the options change: one that comes while "missing" is selected loses to it. */}
      <select id="daily" aria-describedby="daily-hint" ref={(el) => createEffect(() => { p.templates.length; el.value = p.dailyTemplate ?? '' })}
        class="field" style={{ 'max-width': '240px' }} onChange={(e) => p.onDailyTemplate(e.currentTarget.value || null)}>
        <option value="" selected={!p.dailyTemplate}>Blank</option>
        <For each={p.templates}>{(n) => <option value={n.meta.id} selected={n.meta.id === p.dailyTemplate}>{n.meta.title || 'Untitled'}</option>}</For>
        <Show when={missing()}><option value={p.dailyTemplate!} selected>Blank (template missing)</option></Show>
      </select>
    </Row>
  )
}

/** Text to paste somewhere else. Addresses too: this app can't open a browser. */
const CopyText = (p: { title: string; text: string }) => {
  const [said, setSaid] = createSignal('')
  const copy = async () => {
    try { await navigator.clipboard.writeText(p.text); setSaid('Copied.') } catch (e) { setSaid(`Couldn't copy: ${e}`) }
  }
  return (
    <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '10px' }}>
        <h3 style={{ ...heading, flex: 1 }}>{p.title}</h3>
        <span role="status" style={muted}>{said()}</span>
        <Btn label={`Copy: ${p.title}`} onClick={copy}>Copy</Btn>
      </div>
      <pre style={{ margin: 0, padding: '8px 10px', 'border-radius': '6px', background: 'var(--bg)', 'font-family': 'var(--mono)', 'font-size': '12px', 'font-variant-ligatures': 'none', 'user-select': 'all', 'white-space': 'pre-wrap', 'overflow-wrap': 'anywhere' }}>{p.text}</pre>
    </div>
  )
}

function AgentsSection() {
  const [agent] = createResource(() => api.agentStatus().catch(() => ({ running: false })))
  return (
    <>
      <Show when={agent()}>{(a) => (
        <p style={{ margin: 0, color: a().running ? 'var(--text-2)' : 'var(--coral)' }}>
          {a().running ? "Agents can reach Waymark while it's open. When it's closed, they open your notes directly." : "The agent connection couldn't start. Restart Waymark to try again."}
        </p>
      )}</Show>
      <div>
        <AgentsSwitch />
        <p style={{ ...muted, 'margin-top': '4px', 'font-size': '12px' }}>Synced to your devices. Locked notes stay hidden either way.</p>
      </div>
      <CopyText title="Connect Claude Code" text={CLAUDE_CODE} />
      <CopyText title="Any MCP client" text={MCP_CLIENT} />
    </>
  )
}

function AboutSection() {
  const [version] = createResource(() => getVersion().catch(() => ''))
  return (
    <>
      <div>
        <h3 style={{ margin: 0, 'font-size': '18px' }}>{`Waymark ${version() ?? ''}`.trim()}</h3>
        <p style={muted}>Open source · MIT OR Apache-2.0</p>
      </div>
      <CopyText title="Documentation" text={`${REPO}#readme`} />
      <CopyText title="Vim guide" text={`${REPO}/blob/main/docs/vim.md`} />
      <CopyText title="Source code" text={REPO} />
    </>
  )
}

/** Everything Waymark can be told, one section at a time. */
export default function SettingsPanel(props: { start: Section; onClose: () => void } & Daily) {
  let dialog!: HTMLDivElement
  let body!: HTMLDivElement
  const [section, setSection] = createSignal(props.start)
  const [blocked, setBlocked] = createSignal<Block>(false)
  // The window's own × can't be held, but it asks. Told before the key is asked for, so that it is never too late.
  createEffect(() => { api.recoveryKeyShown(blocked() === 'key').catch(() => {}) })
  const close = () => {
    if (blocked()) return
    // What is still being typed in a field counts, as when the field is left.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
    props.onClose()
  }
  const go = (to: Section) => { setSection(to); body.scrollTop = 0 }
  const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') close() }
  onMount(() => { dialog.focus(); window.addEventListener('keydown', onKey) })
  onCleanup(() => window.removeEventListener('keydown', onKey))

  // The backdrop closes on press: a text selection dragged out of the dialog must not close it.
  // The browser would then move the keyboard to what was pressed, which is nothing.
  return (
    <div onMouseDown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); close() } }}
      style={{ position: 'fixed', inset: 0, background: '#0008', display: 'flex', 'align-items': 'center', 'justify-content': 'center', 'z-index': 10 }}>
      <div ref={dialog} role="dialog" aria-modal="true" aria-label="Settings" tabindex="-1"
        style={{ width: '760px', 'max-width': '94vw', height: '520px', 'max-height': '90vh', display: 'flex', overflow: 'hidden', outline: 'none', 'accent-color': 'var(--accent)', background: 'var(--bg-raise)', border: '1px solid var(--line-strong)', 'border-radius': '10px' }}>
        <nav aria-label="Settings sections" style={{ width: '190px', 'flex-shrink': 0, overflow: 'auto', display: 'flex', 'flex-direction': 'column', gap: '2px', padding: '14px 10px', background: 'var(--bg-pane-2)', 'border-right': '1px solid var(--line)' }}>
          <div style={{ padding: '0 8px 10px', 'font-size': '15px', 'font-weight': 600, color: 'var(--text-strong)' }}>Settings</div>
          <For each={SECTIONS}>{([id, name, icon]) => (
            <button class="row" aria-current={section() === id ? 'page' : undefined} disabled={!!blocked()} onClick={() => go(id)}
              style={{ 'flex-shrink': 0, background: section() === id ? 'var(--bg-sel)' : undefined, color: section() === id ? 'var(--text-strong)' : undefined, opacity: blocked() ? 0.5 : 1 }}>
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d={icon} /></svg>
              {name}
            </button>
          )}</For>
          <p class="label" style={{ margin: 'auto 8px 0' }}>Saved on this computer in <code>settings.json</code></p>
        </nav>
        <div style={{ flex: 1, 'min-width': 0, display: 'flex', 'flex-direction': 'column' }}>
          <div style={{ display: 'flex', 'align-items': 'center', padding: '12px 14px 12px 20px', 'border-bottom': '1px solid var(--line)' }}>
            <h2 style={{ margin: 0, 'font-size': '15px', flex: 1 }}>{SECTIONS.find(([id]) => id === section())?.[1]}</h2>
            <button class="icon-btn" aria-label="Close" disabled={!!blocked()} onClick={close} style={{ opacity: blocked() ? 0.5 : 1 }}>×</button>
          </div>
          {/* The window's own notice lies behind this dialog. */}
          <Show when={settingsNotice()}>
            <div role="alert" style={{ padding: '8px 14px 8px 20px', background: '#3a1f1a', color: '#f3c2b5', display: 'flex', gap: '12px' }}>
              <span style={{ flex: 1 }}>{settingsNotice()}</span><button onClick={dismissNotice}>Dismiss</button>
            </div>
          </Show>
          {/* Nothing in the shortcut list takes the focus, so there the scroller does: WebKitGTK won't scroll it otherwise. */}
          <div ref={body} tabindex={section() === 'keyboard' ? 0 : undefined} role={section() === 'keyboard' ? 'region' : undefined} aria-label={section() === 'keyboard' ? 'All shortcuts' : undefined}
            style={{ flex: 1, 'min-height': 0, overflow: 'auto', padding: '14px 20px 20px', display: 'flex', 'flex-direction': 'column', gap: '14px' }}>
            <Switch>
              <Match when={section() === 'general'}>
                <AccentPicker />
                <p style={muted}>A light theme is planned.</p>
                <DailyPicker templates={props.templates} dailyTemplate={props.dailyTemplate} onDailyTemplate={props.onDailyTemplate} />
                <h3 style={heading}>Locked Notes</h3>
                <LockSection onBlock={setBlocked} />
              </Match>
              <Match when={section() === 'editor'}><EditorSection /></Match>
              <Match when={section() === 'keyboard'}>
                <p style={muted}>Shortcuts can't be changed yet.</p>
                {/* Its own box: the columns must not be squeezed to the height left in the dialog. */}
                <div><ShortcutsList /></div>
              </Match>
              <Match when={section() === 'sync'}><SyncSection onBlock={setBlocked} /></Match>
              <Match when={section() === 'agents'}><AgentsSection /></Match>
              <Match when={section() === 'export'}><ExportSection /></Match>
              <Match when={section() === 'about'}><AboutSection /></Match>
            </Switch>
          </div>
        </div>
      </div>
    </div>
  )
}
