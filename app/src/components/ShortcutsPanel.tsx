import { For, onCleanup, onMount, Show } from 'solid-js'
import { settings } from '../lib/settings'
import { formatKeys, type Shortcut, SHORTCUTS } from '../lib/shortcuts'
import { VIM_HELP } from '../lib/vimHelp'

const GROUPS = [...new Set(SHORTCUTS.map((s) => s.group))]

// A spare key that Vim leaves alone still works, so only a row with no other key says anything.
const vimRemark = (s: Shortcut) =>
  settings().editor.vim && s.keys.every((k) => s.vim?.includes(k)) ? (s.id ? 'outside the editor, or from the palette' : 'not with Vim on') : ''

const Kbd = (p: { keys: string }) => (
  <kbd style={{ padding: '1px 6px', border: '1px solid var(--line-strong)', 'border-radius': '5px', background: 'var(--bg)', 'font-family': 'var(--mono)', 'font-size': '11px', 'font-variant-ligatures': 'none' }}>{p.keys}</kbd>
)

const heading = { margin: '0 0 4px', 'font-size': '12px', color: 'var(--accent)' } as const
const list = { margin: '0 0 16px', padding: 0, 'list-style': 'none' } as const
const item = { 'min-height': '30px', display: 'flex', 'align-items': 'center', gap: '10px', 'border-bottom': '1px solid var(--line)', 'break-inside': 'avoid' } as const

/** Every shortcut, then the Vim help. In as many columns as fit. */
export function ShortcutsList() {
  return (
    <div style={{ columns: '300px', 'column-gap': '32px' }}>
      <For each={GROUPS}>{(group) => (
        <section aria-label={group}>
          <h3 style={heading}>{group}</h3>
          <ul style={list}>
            <For each={SHORTCUTS.filter((s) => s.group === group)}>{(s) => (
              <li style={item}>
                <span style={{ flex: 1 }}>
                  {s.label}
                  <Show when={vimRemark(s)}><div style={{ 'font-size': '11px', color: 'var(--muted)' }}>{vimRemark(s)}</div></Show>
                </span>
                <For each={s.keys}>{(k) => <Kbd keys={formatKeys(k)} />}</For>
              </li>
            )}</For>
          </ul>
        </section>
      )}</For>
      <h3 style={{ margin: '0 0 8px', 'font-size': '14px' }}>Vim</h3>
      <For each={VIM_HELP}>{(part) => (
        <section aria-label={part.title}>
          <h4 style={heading}>{part.title}</h4>
          <ul style={list}>
            <For each={part.rows}>{([keys, what]) => (
              <li style={item}>
                <span style={{ flex: 1 }}>{what}</span>
                <Kbd keys={keys} />
              </li>
            )}</For>
          </ul>
        </section>
      )}</For>
    </div>
  )
}

/** The list in a dialog of its own. */
export default function ShortcutsPanel(props: { onClose: () => void }) {
  let dialog!: HTMLDivElement
  const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') props.onClose() }
  onMount(() => { dialog.focus(); window.addEventListener('keydown', onKey) })
  onCleanup(() => window.removeEventListener('keydown', onKey))

  // The backdrop closes on press: a text selection dragged out of the dialog must not close it.
  return (
    <div onMouseDown={(e) => { if (e.target === e.currentTarget) props.onClose() }}
      style={{ position: 'fixed', inset: 0, background: '#0008', display: 'flex', 'align-items': 'center', 'justify-content': 'center', 'z-index': 10 }}>
      <div ref={dialog} role="dialog" aria-modal="true" aria-label="Keyboard shortcuts" tabindex="-1"
        style={{ width: '1000px', 'max-width': '94vw', 'max-height': '90vh', display: 'flex', 'flex-direction': 'column', outline: 'none', background: 'var(--bg-raise)', border: '1px solid var(--line-strong)', 'border-radius': '10px' }}>
        <div style={{ display: 'flex', 'align-items': 'center', padding: '12px 14px 12px 20px', 'border-bottom': '1px solid var(--line)' }}>
          <h2 style={{ margin: 0, 'font-size': '15px', flex: 1 }}>Keyboard shortcuts</h2>
          <button class="icon-btn" aria-label="Close" onClick={props.onClose}>×</button>
        </div>
        {/* Focusable, so the arrow keys can scroll it: nothing in the list is. */}
        <div tabindex="0" style={{ 'min-height': 0, overflow: 'auto', padding: '14px 20px 4px' }}>
          <ShortcutsList />
        </div>
      </div>
    </div>
  )
}
