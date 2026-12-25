// @vitest-environment jsdom
import { undo } from '@codemirror/commands'
import { EditorView } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, render, screen, waitFor } from '@solidjs/testing-library'
import { createSignal, For } from 'solid-js'
import { afterEach, beforeAll, beforeEach, expect, test } from 'vitest'
import { loadSettings, updateSettings } from '../lib/settings'
import { installFakeVault } from '../test/fakeVault'
import EditorPane, { PANE_EVENT } from './EditorPane'

beforeAll(() => {
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
let vault: ReturnType<typeof installFakeVault>
beforeEach(async () => { localStorage.clear(); vault = installFakeVault(); await loadSettings() })
afterEach(async () => { cleanup(); await new Promise((r) => setTimeout(r)); clearMocks() })

const seed = (id: string, body: string) => vault.notes.set(id, {
  body,
  meta: { id, title: id, notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 1, updatedAt: 1, template: false, due: null, reminder: null },
})
const open = async (first: string) => {
  const [id, setId] = createSignal(first)
  const none = () => {}
  render(() => <EditorPane noteId={id()} paneId="p1" path="" focused template={false}
    onFocus={none} onSaved={none} onBody={none} onCursor={none} onVimMode={none} onWikilink={none} />)
  const view = EditorView.findFromDOM(document.querySelector<HTMLElement>('.cm-editor')!)!
  await waitFor(() => expect(view.state.doc.toString()).toBe(vault.notes.get(first)!.body))
  return { view, setId }
}
// jsdom counts a `ch` as half the font size.
const look = (view: EditorView) => {
  const css = (selector: string) => getComputedStyle(view.dom.querySelector(selector)!)
  return {
    size: getComputedStyle(view.dom).fontSize,
    width: css('.cm-content').maxWidth,
    gutters: css('.cm-gutters').display,
    spelling: view.contentDOM.getAttribute('spellcheck'),
    tab: view.state.tabSize,
  }
}

test('settings apply to an open editor and to the next note', async () => {
  seed('one', 'first note')
  seed('two', 'second note')
  const { view, setId } = await open('one')
  expect(look(view)).toEqual({ size: '13px', width: `${100 * 13 / 2}px`, gutters: 'none', spelling: 'false', tab: 2 })
  view.dispatch({ changes: { from: 0, insert: 'my ' }, selection: { anchor: 3, head: 8 }, userEvent: 'input.type' })

  await updateSettings({ editor: { fontSize: 17, lineNumbers: true, spellCheck: true, lineWidth: 'narrow', tabSize: 4 } })
  const wanted = { size: '17px', width: `${72 * 17 / 2}px`, gutters: 'flex', spelling: 'true', tab: 4 }
  expect(look(view)).toEqual(wanted)
  expect(view.state.doc.toString()).toBe('my first note')
  expect(view.state.selection.main.toJSON()).toEqual({ anchor: 3, head: 8 })
  undo(view)
  expect(view.state.doc.toString()).toBe('first note')

  setId('two')
  await waitFor(() => expect(view.state.doc.toString()).toBe('second note'))
  expect(look(view)).toEqual(wanted)
  await updateSettings({ editor: { lineWidth: 'full' } })
  expect(look(view).width).toBe('none')
  const before = view.state
  await updateSettings({ layout: { sidebarWidth: 300 } })
  expect(view.state).toBe(before)
})

test('Tab indents in the pane', async () => {
  seed('one', '- a\n- b')
  const { view } = await open('one')
  view.dispatch({ selection: { anchor: 7 } })
  view.contentDOM.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', keyCode: 9, bubbles: true, cancelable: true }))
  expect(view.state.doc.toString()).toBe('- a\n  - b')
  expect(screen.getByLabelText('Title')).toBeTruthy()
})

test('the editor that gets the focus reports its own Vim mode and caret', async () => {
  await updateSettings({ editor: { vim: true } })
  localStorage.setItem('waymark.mode.p2', 'source') // the right pane starts with the preview
  seed('one', 'a\nb')
  seed('two', 'c')
  const [focused, setFocused] = createSignal('p1')
  const footer: { mode?: string | null; line?: number } = {}
  const none = () => {}
  // As in the window: what the pane without the focus reports isn't shown.
  render(() => <For each={[['p1', 'one'], ['p2', 'two']]}>{([pane, note]) =>
    <EditorPane noteId={note} paneId={pane} path="" focused={focused() === pane} template={false}
      onFocus={() => setFocused(pane)} onSaved={none} onBody={none} onWikilink={none}
      onCursor={(c) => { if (focused() === pane) footer.line = c.line }}
      onVimMode={(m) => { if (focused() === pane) footer.mode = m }} />}</For>)
  const [left, right] = [...document.querySelectorAll<HTMLElement>('.cm-editor')].map((e) => EditorView.findFromDOM(e)!)
  await waitFor(() => expect([left, right].map((v) => v.state.doc.toString())).toEqual(['a\nb', 'c']))
  /** Ctrl+1 and Ctrl+2. */
  const go = (pane: string) => { setFocused(pane); window.dispatchEvent(new CustomEvent(PANE_EVENT, { detail: 'focus' })) }

  go('p1')
  left.dispatch({ selection: { anchor: 2 } })
  Vim.handleKey(getCM(left)!, 'i', 'user')
  expect(footer).toEqual({ mode: 'INSERT', line: 2 })
  go('p2')
  expect(footer).toEqual({ mode: 'NORMAL', line: 1 })
  go('p1')
  expect(footer).toEqual({ mode: 'INSERT', line: 2 })
})
