// @vitest-environment jsdom
import { undo } from '@codemirror/commands'
import { EditorView } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { createSignal, For, type JSX, Show } from 'solid-js'
import { afterEach, beforeAll, beforeEach, describe, expect, test, vi } from 'vitest'
import { api, type NoteMeta } from '../api'
import { saves } from '../lib/saves'
import { loadSettings, updateSettings } from '../lib/settings'
import { installFakeVault } from '../test/fakeVault'
import EditorPane, { PANE_EVENT, RELOAD_EVENT } from './EditorPane'

beforeAll(() => {
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
let vault: ReturnType<typeof installFakeVault>
beforeEach(async () => { localStorage.clear(); vault = installFakeVault(); await loadSettings() })
afterEach(async () => { vi.restoreAllMocks(); cleanup(); await new Promise((r) => setTimeout(r)); clearMocks() })

const seed = (id: string, body: string) => vault.notes.set(id, {
  body,
  meta: { id, title: id, notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 1, updatedAt: 1, template: false, due: null, reminder: null },
})
const none = () => {}
const Pane = (p: { id: string; pane?: 'p1' | 'p2'; bar?: JSX.Element; onSaved?: (m: NoteMeta) => void }) => <EditorPane noteId={p.id} paneId={p.pane ?? 'p1'} path="" focused={!p.pane} template={false} bar={p.bar}
  onFocus={none} onSaved={p.onSaved ?? none} onBody={none} onCursor={none} onVimMode={none} onWikilink={none} onVim={none} />
const show = (first: string) => {
  const [id, setId] = createSignal(first), onSaved = vi.fn<(m: NoteMeta) => void>()
  render(() => <Pane id={id()} onSaved={onSaved} />)
  return { view: EditorView.findFromDOM(document.querySelector<HTMLElement>('.cm-editor')!)!, setId, onSaved }
}
const open = async (first: string) => {
  const shown = show(first)
  await waitFor(() => expect(shown.view.state.doc.toString()).toBe(vault.notes.get(first)!.body))
  return shown
}
/** How wide the text can get in an editor of 1600 px. Measured like this because jsdom has no layout; it counts a `ch` as half the font size. */
const textWidth = (view: EditorView) => {
  const { maxWidth } = getComputedStyle(view.contentDOM), line = getComputedStyle(view.contentDOM.querySelector('.cm-line')!)
  const px = (s: string) => Function(`return ${s.replace(/calc/g, '').replace(/max\(/g, 'Math.max(').replace(/100%/g, '1600').replace(/px/g, '')}`)() as number
  expect(maxWidth).toMatch(/^(none|)$/) // a click beside the text is still in the editor
  return 1600 - px(line.paddingLeft) - px(line.paddingRight)
}
const look = (view: EditorView) => {
  const css = (selector: string) => getComputedStyle(view.dom.querySelector(selector)!)
  return {
    size: getComputedStyle(view.dom).fontSize,
    width: textWidth(view),
    gutters: css('.cm-gutters').display,
    spelling: view.contentDOM.getAttribute('spellcheck'),
    tab: view.state.tabSize,
  }
}

test('settings apply to an open editor and to the next note', async () => {
  seed('one', 'first note')
  seed('two', 'second note')
  const { view, setId } = await open('one')
  expect(look(view)).toEqual({ size: '13px', width: 100 * 13 / 2, gutters: 'none', spelling: 'false', tab: 2 })
  view.dispatch({ changes: { from: 0, insert: 'my ' }, selection: { anchor: 3, head: 8 }, userEvent: 'input.type' })

  await updateSettings({ editor: { fontSize: 17, lineNumbers: true, spellCheck: true, lineWidth: 'narrow', tabSize: 4 } })
  const wanted = { size: '17px', width: 72 * 17 / 2, gutters: 'flex', spelling: 'true', tab: 4 }
  expect(look(view)).toEqual(wanted)
  expect(view.state.doc.toString()).toBe('my first note')
  expect(view.state.selection.main.toJSON()).toEqual({ anchor: 3, head: 8 })
  undo(view)
  expect(view.state.doc.toString()).toBe('first note')

  setId('two')
  await waitFor(() => expect(view.state.doc.toString()).toBe('second note'))
  expect(look(view)).toEqual(wanted)
  await updateSettings({ editor: { lineWidth: 'full' } })
  expect(look(view).width).toBeGreaterThan(1590)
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
      onFocus={() => setFocused(pane)} onSaved={none} onBody={none} onWikilink={none} onVim={none}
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

describe('until the note is loaded', () => {
  /** Holds the answer to the next load back until `go()`. */
  const slowly = () => {
    let go = () => {}
    const real = api.note, gate = new Promise<void>((r) => { go = r })
    vi.spyOn(api, 'note').mockImplementation(async (id) => { const n = await real(id); await gate; return n })
    return () => go()
  }
  const wait = (ms = 20) => new Promise((r) => setTimeout(r, ms))
  const typeInto = async (view: EditorView, text: string) => {
    view.dispatch({ changes: { from: 0, insert: text }, userEvent: 'input.type' })
    view.contentDOM.querySelector('.cm-line')!.append(text) // as the browser does it
    await wait()
  }
  const send = (view: EditorView, type: string, data: object) => {
    const transfer = { getData: () => 'XYZ', types: ['text/plain'], files: [], ...data }
    view.contentDOM.dispatchEvent(Object.assign(new Event(type, { bubbles: true, cancelable: true }), { clipboardData: transfer, dataTransfer: transfer, clientX: 0, clientY: 0 }))
  }
  const sent = () => vault.sync.calls.filter((c) => ['apply_edit', 'add_image', 'set_title'].includes(c.cmd))
  /** Nothing from before the load was sent, and typing now goes where it is typed. */
  const thenAllIsWell = async (view: EditorView, body: string) => {
    await waitFor(() => expect(view.state.doc.toString()).toBe(body))
    await wait()
    expect(sent()).toEqual([])
    expect(vault.notes.get('one')!.body).toBe(body)
    view.dispatch({ changes: { from: body.length, insert: 'END' }, userEvent: 'input.type' })
    await waitFor(() => expect(vault.notes.get('one')!.body).toBe(body + 'END'))
    expect(view.state.doc.toString()).toBe(body + 'END')
  }

  test.each<[string, (view: EditorView) => unknown]>([
    ['a click and typing', (view) => { view.focus(); return typeInto(view, 'XYZ') }],
    ['Ctrl+1 and typing', (view) => { window.dispatchEvent(new CustomEvent(PANE_EVENT, { detail: 'focus' })); return typeInto(view, 'XYZ') }],
    ['a paste', (view) => send(view, 'paste', {})],
    ['a pasted picture', (view) => send(view, 'paste', { files: [new File(['x'], 'x.png', { type: 'image/png' })] })],
    ['a drop', (view) => send(view, 'drop', {})],
    ['a toolbar button', () => screen.getByLabelText('Heading 1').click()],
  ])('%s changes nothing', async (_, act) => {
    seed('one', 'text one')
    const go = slowly()
    const { view } = show('one')
    await wait()
    await act(view)
    expect(view.state.doc.toString()).toBe('')
    go()
    await thenAllIsWell(view, 'text one')
  })

  test('a Vim command changes nothing', async () => {
    seed('one', 'text one')
    await updateSettings({ editor: { vim: true } })
    Vim.getRegisterController().pushText('"', 'yank', 'XYZ', false, false)
    const go = slowly()
    const { view } = show('one')
    await wait()
    for (const key of ['p', 'P', 'o', '<Esc>', 'i']) Vim.handleKey(getCM(view)!, key, 'user')
    getCM(view)!.replaceSelection('XYZ')
    await typeInto(view, 'XYZ')
    expect(view.state.doc.toString()).toBe('')
    go()
    await thenAllIsWell(view, 'text one')
  })

  test('undo and typing in the note shown before change neither note', async () => {
    seed('one', 'text one')
    seed('two', 'text two')
    const { view, setId } = await open('two')
    view.dispatch({ changes: { from: 0, insert: 'my ' }, userEvent: 'input.type' })
    await waitFor(() => expect(vault.notes.get('two')!.body).toBe('my text two'))
    vault.sync.calls.length = 0
    const go = slowly()
    setId('one')
    await wait()
    undo(view)
    await typeInto(view, 'XYZ')
    expect(view.state.doc.toString()).toBe('my text two')
    go()
    await thenAllIsWell(view, 'text one')
    expect(vault.notes.get('two')!.body).toBe('my text two')
  })

  test('what the other pane types meanwhile is there after the load, once', async () => {
    seed('one', 'text one')
    const { view } = await open('one')
    const go = slowly()
    const none = () => {}
    render(() => <EditorPane noteId="one" paneId="p3" path="" focused={false} template={false}
      onFocus={none} onSaved={none} onBody={none} onCursor={none} onVimMode={none} onWikilink={none} onVim={none} />)
    const other = EditorView.findFromDOM(document.querySelectorAll<HTMLElement>('.cm-editor')[1])!
    await wait()
    view.dispatch({ changes: { from: 8, insert: ' more' }, userEvent: 'input.type' })
    await wait()
    go()
    await waitFor(() => expect(other.state.doc.toString()).toBe('text one more'))
    await wait()
    expect(other.state.doc.toString()).toBe('text one more')
    expect(vault.notes.get('one')!.body).toBe('text one more')
  })

  test('a click loads a note again that failed to load', async () => {
    seed('one', 'text one')
    vi.spyOn(api, 'note').mockRejectedValueOnce(new Error('disk'))
    const { view } = show('one')
    await wait()
    await typeInto(view, 'XYZ')
    expect(view.state.doc.toString()).toBe('')
    fireEvent.mouseDown(view.scrollDOM)
    await thenAllIsWell(view, 'text one')
    fireEvent.mouseDown(view.scrollDOM)
    expect(api.note).toHaveBeenCalledTimes(2)
  })

  test('the title waits too, and the keyboard comes with the note', async () => {
    seed('one', 'text one')
    const go = slowly()
    const { view } = show('one')
    const title = screen.getByPlaceholderText<HTMLInputElement>('Untitled')
    title.focus()
    expect(title.readOnly).toBe(true)
    window.dispatchEvent(new CustomEvent(PANE_EVENT, { detail: 'focus' }))
    expect(document.activeElement).toBe(document.body)
    go()
    await waitFor(() => expect(view.hasFocus).toBe(true))
    expect(title.readOnly).toBe(false)
  })
})

// The heights are made up: jsdom has no layout.
test.each([['at the bottom', 590, 1], ['further up', 300, 0], ['scrolled out of sight', 900, 0]])('a bar above the text: the line with the cursor, %s', async (_, bottom, scrolls) => {
  seed('one', 'text')
  const [bar, setBar] = createSignal(false)
  render(() => <Pane id="one" bar={<Show when={bar()}><p ref={(el) => Object.defineProperty(el, 'offsetHeight', { value: 50 })}>a question</p></Show>} />)
  const view = EditorView.findFromDOM(document.querySelector<HTMLElement>('.cm-editor')!)!
  await waitFor(() => expect(view.state.doc.toString()).toBe('text'))
  view.focus()
  vi.spyOn(view.scrollDOM, 'getBoundingClientRect').mockReturnValue({ top: 100, bottom: 600 } as DOMRect)
  vi.spyOn(view, 'coordsAtPos').mockImplementation(() => ({ top: bottom + 30, bottom: bottom + 50, left: 0, right: 0 })) // 50 lower than before the bar
  const moved = vi.spyOn(EditorView, 'scrollIntoView')
  setBar(true)
  expect(moved).toHaveBeenCalledTimes(scrolls)
  setBar(false)
  expect(moved).toHaveBeenCalledTimes(scrolls)
})

describe('the note is read again, as after Update Links', () => {
  const reload = (id: string) => window.dispatchEvent(new CustomEvent(RELOAD_EVENT, { detail: { id } }))
  /** Links to a renamed note change in the vault. */
  const relink = (from: string, to: string) => { const n = vault.notes.get('one')!; n.body = n.body.split(`[[${from}]]`).join(`[[${to}]]`) }
  /** Holds the answer to the next load back until `go()`. */
  const slowly = () => {
    let go = () => {}
    const real = api.note, gate = new Promise<void>((r) => { go = r })
    vi.spyOn(api, 'note').mockImplementationOnce(async (id) => { const n = await real(id); await gate; return n })
    return () => go()
  }
  const wait = (ms = 20) => new Promise((r) => setTimeout(r, ms))
  const at = (view: EditorView) => { const { head } = view.state.selection.main; const t = view.state.doc.toString(); return `${t.slice(0, head)}|${t.slice(head)}` }

  test('the cursor stays by its words between two links', async () => {
    seed('one', '[[Old]]\nask [[Old]] about it then [[Old]] too\n[[Old]]')
    const { view } = await open('one')
    view.dispatch({ selection: { anchor: view.state.doc.toString().indexOf(' then') } })
    for (const [from, to] of [['Old', 'A longer title'], ['A longer title', 'K']]) {
      relink(from, to)
      reload('one')
      await waitFor(() => expect(at(view)).toBe(`[[${to}]]\nask [[${to}]] about it| then [[${to}]] too\n[[${to}]]`))
    }
  })

  test('a table that is being typed in lines up when it is left', async () => {
    seed('one', 'see [[Old]]\n\n| note    | kg |\n|---------|----|\n| [[Old]] | 1  |\n| tea     | 2  |\n\nand [[Old]]')
    const { view } = await open('one')
    const cell = view.state.doc.toString().indexOf('1 ') + 1
    view.dispatch({ changes: { from: cell, insert: '00' }, selection: { anchor: cell + 2 }, userEvent: 'input.type' })
    await waitFor(() => expect(vault.notes.get('one')!.body).toContain('100'))
    relink('Old', 'A longer title')
    reload('one')
    await waitFor(() => expect(at(view)).toContain('| [[A longer title]] | 100|  |\n'))
    view.dispatch({ selection: { anchor: 0 } })
    await waitFor(() => expect(view.state.doc.toString()).toContain('| [[A longer title]] | 100 |\n| tea                | 2   |\n'))
  })

  test.each([['at once', 0], ['a moment later', 20]])('what is typed %s, before the answer, stays: in the text and in the title', async (_, ms) => {
    seed('one', 'see [[Old]] now')
    const { view } = await open('one')
    relink('Old', 'New')
    const go = slowly(), title = screen.getByLabelText('Title') as HTMLInputElement
    reload('one')
    if (ms) await wait(ms)
    view.dispatch({ changes: { from: view.state.doc.length, insert: ', typed' }, userEvent: 'input.type' })
    title.focus()
    fireEvent.input(title, { target: { value: 'one more' } })
    await wait()
    go()
    await wait()
    expect(title.value).toBe('one more')
    await waitFor(() => expect(view.state.doc.toString()).toBe('see [[New]] now, typed'))
    view.dispatch({ changes: { from: view.state.doc.length, insert: '!' }, userEvent: 'input.type' })
    await waitFor(() => expect(vault.notes.get('one')).toMatchObject({ body: 'see [[New]] now, typed!', meta: { title: 'one more' } }))
    expect(view.state.doc.toString()).toBe('see [[New]] now, typed!')
  })

  test('a letter typed and taken back in the title meanwhile: the field says what is stored', async () => {
    seed('one', 'see [[Old]] now')
    const { onSaved } = await open('one')
    const title = screen.getByLabelText('Title') as HTMLInputElement, real = api.note
    let go = () => {}
    const gate = new Promise<void>((r) => { go = r })
    title.focus()
    vi.spyOn(api, 'note').mockImplementationOnce(async (id) => {
      fireEvent.input(title, { target: { value: 'ones' } })
      await saves.flush(id)
      const n = await real(id) // with the letter
      fireEvent.input(title, { target: { value: 'one' } })
      await gate
      return n
    })
    onSaved.mockClear()
    reload('one')
    await wait()
    go()
    await wait()
    expect(title.value).toBe('one')
    expect(vault.notes.get('one')!.meta.title).toBe('one')
    expect(onSaved.mock.lastCall![0].title).toBe('one') // as its tab
  })

  test('the same note in both panes: a letter typed in the one that has the old text goes where it was typed', async () => {
    seed('one', '[[Old]] and [[Old]] here')
    render(() => <><Pane id="one" /><Pane id="one" pane="p2" /></>)
    const [left, right] = [...document.querySelectorAll<HTMLElement>('.cm-editor')].map((el) => EditorView.findFromDOM(el)!)
    await waitFor(() => expect([left, right].map((v) => v.state.doc.toString())).toEqual(['[[Old]] and [[Old]] here', '[[Old]] and [[Old]] here']))
    right.dispatch({ selection: { anchor: right.state.doc.length } })
    const real = api.note
    let go = () => {}, asked = 0
    const gate = new Promise<void>((r) => { go = r })
    vi.spyOn(api, 'note').mockImplementation(async (id) => { const late = ++asked === 2; const n = await real(id); if (late) await gate; return n })
    relink('Old', 'A longer title')
    reload('one')
    await waitFor(() => expect(left.state.doc.toString()).toContain('longer'))
    right.dispatch({ changes: { from: right.state.selection.main.head, insert: '!' }, selection: { anchor: right.state.selection.main.head + 1 }, userEvent: 'input.type' })
    await wait()
    go()
    await wait(50)
    const want = '[[A longer title]] and [[A longer title]] here!'
    expect(vault.notes.get('one')!.body).toBe(want)
    expect([left, right].map((v) => v.state.doc.toString())).toEqual([want, want])
    expect(at(right)).toBe(`${want}|`)
  })
})
