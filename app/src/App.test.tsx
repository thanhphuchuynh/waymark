// @vitest-environment jsdom
import { emit } from '@tauri-apps/api/event'
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest'
import App from './App'
import { api, serverLine, type NoteMeta } from './api'
import { EditorView } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import { cachedDrawing, draw } from './lib/diagrams'
import { saves } from './lib/saves'
import { installFakeVault } from './test/fakeVault'
import { FakeWorker } from './test/fakeWorker'

beforeAll(() => {
  // CodeMirror measures layout; jsdom has no layout engine.
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { localStorage.clear(); vault = installFakeVault() })
// The app unlistens through promises after it is removed; the mocks must outlive them.
afterEach(async () => { cleanup(); await new Promise(r => setTimeout(r)); clearMocks() })

const typeName = async (name: string) => {
  const input = await screen.findByLabelText('Notebook name')
  fireEvent.input(input, { target: { value: name } })
  fireEvent.keyDown(input, { key: 'Enter' })
}
const library = () => within(screen.getByRole('navigation', { name: 'Library' }))

test('create a notebook and a titled note in it', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  fireEvent.click(screen.getByLabelText('New notebook'))
  await typeName('Work')
  fireEvent.click(await library().findByLabelText('New note in Work'))
  const title = await screen.findByPlaceholderText('Untitled')
  fireEvent.input(title, { target: { value: 'Sync protocol' } })
  await waitFor(() => expect(library().getByText('Sync protocol')).toBeTruthy(), { timeout: 2000 })
  expect(screen.getByRole('tab', { selected: true }).textContent).toContain('Sync protocol')
  expect(screen.getByText('Work / Sync protocol')).toBeTruthy()
})

test('deleting a notebook moves its note to Trash, restore brings it back unfiled', async () => {
  render(() => <App />)
  fireEvent.click(await screen.findByLabelText('New notebook'))
  await typeName('Work')
  fireEvent.click(await library().findByLabelText('New note in Work'))
  await screen.findByPlaceholderText('Untitled')
  fireEvent.click(library().getByLabelText('Delete notebook Work'))
  fireEvent.click(within(screen.getByRole('alertdialog')).getByText('Delete'))
  await waitFor(() => expect(library().queryByText('Work')).toBeNull())
  expect(screen.queryByRole('tab')).toBeNull() // its tab closed
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByLabelText('Restore Untitled'))
  fireEvent.click(screen.getByLabelText('Notes'))
  await library().findByText('Unfiled')
  expect([...vault.notes.values()][0].meta.notebookId).toBeNull()
})

test('palette survives odd search text and opens notes', async () => {
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  const title = await screen.findByPlaceholderText('Untitled')
  fireEvent.input(title, { target: { value: 'Loro notes' } })
  await waitFor(() => expect(library().getByText('Loro notes')).toBeTruthy(), { timeout: 2000 })
  fireEvent.keyDown(window, { key: 'k', metaKey: true })
  const box = await screen.findByLabelText('Search notes and commands')
  fireEvent.input(box, { target: { value: '"unclosed' } })
  await new Promise((r) => setTimeout(r, 200))
  expect(screen.queryByRole('alert')).toBeNull()
  fireEvent.input(box, { target: { value: 'loro' } })
  await within(screen.getByRole('dialog')).findByText('Loro notes')
})

test('split opens the note in a second pane, closing its last tab removes the pane', async () => {
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  const right = await screen.findByRole('region', { name: 'Right pane' })
  fireEvent.click(within(right).getByLabelText('Close Untitled'))
  await waitFor(() => expect(screen.queryByRole('region', { name: 'Right pane' })).toBeNull())
})

test('status set in the info panel shows the note under that status', async () => {
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  const panel = within(screen.getByRole('complementary', { name: 'Note details' }))
  fireEvent.change(await panel.findByLabelText('Status'), { target: { value: 'active' } })
  fireEvent.click(screen.getByLabelText('Statuses'))
  const activeGroup = await library().findByText('Active')
  fireEvent.click(activeGroup)
  await library().findByText('Untitled')
})

test('typing in two panes on the same note keeps both copies and the saved note identical', async () => {
  const { EditorView } = await import('@codemirror/view')
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  await screen.findByRole('region', { name: 'Right pane' })
  await new Promise((r) => setTimeout(r, 50))
  const views = [...document.querySelectorAll('.cm-editor')].map((el) => EditorView.findFromDOM(el as HTMLElement)!)
  expect(views.length).toBe(2)
  views[0].dispatch({ changes: { from: 0, insert: 'hello ' } })
  views[1].dispatch({ changes: { from: views[1].state.doc.length, insert: 'world' } })
  expect(views[0].state.doc.toString()).toBe('hello world')
  expect(views[1].state.doc.toString()).toBe('hello world')
  await waitFor(() => expect([...vault.notes.values()][0].body).toBe('hello world'), { timeout: 2000 })
})

test('a save that fails is reported, not silently dropped', async () => {
  const { EditorView } = await import('@codemirror/view')
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  await new Promise((r) => setTimeout(r, 50))
  const view = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
  vault.notes.clear() // the Vault now rejects every save of this note
  view.dispatch({ changes: { from: 0, insert: 'lost?' } })
  const alert = await screen.findByRole('alert', {}, { timeout: 2000 })
  expect(alert.textContent).toContain("Couldn't save")
})

test('pasting an image file inserts a link to the stored image', async () => {
  const { EditorView } = await import('@codemirror/view')
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  await new Promise((r) => setTimeout(r, 50))
  const view = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
  const file = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], 'shot.png', { type: 'image/png' })
  fireEvent.paste(view.contentDOM, { clipboardData: { files: [file], types: ['Files'], getData: () => '' } })
  await waitFor(() => expect(view.state.doc.toString()).toBe(`![](wm-img://${'a'.repeat(64)})\n`))
})

test('notes an agent changed carry an amber dot until the user edits them', async () => {
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  const title = await screen.findByPlaceholderText('Untitled')
  fireEvent.input(title, { target: { value: 'Agent notes' } })
  await waitFor(() => expect(library().getByText('Agent notes')).toBeTruthy(), { timeout: 2000 })
  const n = [...vault.notes.values()][0]
  n.meta = { ...n.meta, agent: true }
  const { emit } = await import('@tauri-apps/api/event')
  await emit('waymark://synced') // what the app's agent endpoint sends after a tool call
  expect(await library().findByLabelText('Edited by an agent')).toBeTruthy()
})

test('a failing background save is shown until saving works again', async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true })
  vault.sync.saveError = "Couldn't save your notes: disk full"
  render(() => <App />)
  expect(await screen.findByText(/disk full/)).toBeTruthy()
  vault.sync.saveError = null
  await vi.advanceTimersByTimeAsync(5000)
  await waitFor(() => expect(screen.queryByText(/disk full/)).toBeNull())
  vi.useRealTimers()
})

test('changes arriving from elsewhere keep the cursor where the user is typing', async () => {
  const { EditorView } = await import('@codemirror/view')
  const { emit } = await import('@tauri-apps/api/event')
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  await new Promise((r) => setTimeout(r, 50))
  const view = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
  view.dispatch({ changes: { from: 0, insert: 'hello world' }, selection: { anchor: 5 } })
  const n = [...vault.notes.values()][0]
  await waitFor(() => expect(n.body).toBe('hello world'), { timeout: 2000 })

  await emit('waymark://synced') // e.g. an agent only searched: nothing changed
  await new Promise((r) => setTimeout(r, 100))
  expect(view.state.selection.main.head).toBe(5)

  n.body = '>> hello world' // another device prepended text
  await emit('waymark://synced')
  await waitFor(() => expect(view.state.doc.toString()).toBe('>> hello world'))
  expect(view.state.selection.main.head).toBe(8)
})

test('a note with Windows line ends is saved as the editor shows it', async () => {
  const meta = { id: 'w', title: 'From Windows', notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 1, updatedAt: 1, template: false, due: null, reminder: null }
  const n = { meta, body: '# List\r\n\r\n| Item | Kg |\r\n|---|---|\r\n| tea | 12 |\r\n| milk | 8 |\r\n\r\nend\r\nlast' }
  vault.notes.set('w', n)
  render(() => <App />)
  fireEvent.click(await library().findByText('Unfiled'))
  fireEvent.click(await library().findByText('From Windows'))
  const view = await waitFor(() => {
    const v = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
    expect(v.state.doc.lines).toBe(9)
    return v
  })
  const text = () => view.state.doc.toString()
  const type = (from: number, to: number, insert: string) => view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: 'input.type' })
  const isSaved = () => waitFor(() => {
    expect(n.body.replace(/\r\n/g, '\n')).toBe(text())
    expect(n.body).not.toMatch(/\r(?!\n)/)
  })
  const inTea = text().indexOf('tea') + 3
  type(inTea, inTea, 's')
  view.dispatch({ selection: { anchor: 0 }, userEvent: 'select' }) // out of the table
  await new Promise((r) => setTimeout(r, 50))
  expect(text()).toMatch(/^\| teas +\| 12 +\|$/m)
  await isSaved()
  const end = () => view.state.doc.lineAt(text().indexOf('end')).to
  type(end(), end(), '.') // at the end of a line, and more while that is being saved
  await Promise.resolve()
  type(end(), end(), '\nmore')
  await isSaved()
  const join = text().indexOf('\nlast')
  type(join, join + 1, ' ') // two lines become one
  await isSaved()
  expect(text().endsWith('\n\nend.\nmore last')).toBe(true)
  expect(n.body.startsWith('# List\r\n\r\n| Item')).toBe(true)
  // A sync that brings nothing new leaves the cursor and the undo steps.
  const { head } = view.state.selection.main
  await emit('waymark://synced')
  await new Promise((r) => setTimeout(r, 50))
  expect(view.state.selection.main.head).toBe(head)
  fireEvent.keyDown(view.contentDOM, { key: 'z', code: 'KeyZ', ctrlKey: true })
  await isSaved()
})

test('clicking a reminder notification opens its note', async () => {
  const { emit } = await import('@tauri-apps/api/event')
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  fireEvent.click(screen.getByLabelText('Close Untitled'))
  fireEvent.click(screen.getByLabelText('Trash'))
  expect(screen.queryByRole('tab')).toBeNull()

  await emit('waymark://open-note', [...vault.notes.keys()][0])
  expect(await screen.findByRole('tab', { selected: true })).toBeTruthy()
  expect(screen.getByLabelText('Notes').getAttribute('aria-pressed')).toBe('true')
})

test('notes that could not be read are reported when the app opens', async () => {
  vault.sync.unreadable = ['0198-bad']
  render(() => <App />)
  expect(await screen.findByText(/1 note couldn't be read/)).toBeTruthy()
  // Sync put it right. The other one was found since: it is in the lists, not hidden.
  vault.sync.unreadable = ['0198-other']
  await emit('waymark://synced')
  await waitFor(() => expect(screen.queryByText(/couldn't be read/)).toBeNull())
})

test('a damaged note is not called a failed sync', () => {
  const status = { folder: null, server: 'https://notes.example.com', user: 'ana', locked: false, lastSync: 1, error: '' }
  const damaged = "Couldn't read the note “Plans” on this computer. The rest is synced."
  expect(serverLine({ ...status, error: damaged })).toBe(damaged)
  const left = "Couldn't remove the readable copy of “Plans” on this computer."
  expect(serverLine({ ...status, error: left })).toBe(left)
  expect(serverLine({ ...status, error: 'disk full' })).toBe('Sync failed · disk full')
})

test('a note no held key opens shows the placeholder and its text is gone', async () => {
  render(() => <App />)
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  const id = [...vault.notes.keys()][0]
  vault.away.push(id)
  await emit('waymark://synced')
  await screen.findByText('This note is locked')
  expect(screen.queryByPlaceholderText('Untitled')).toBeNull()
})

test('closing sends the held typing, then reports back', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  await emit('waymark://quit')
  await waitFor(() => expect(vault.sync.calls.find((c) => c.cmd === 'quit_ready')?.args).toEqual({ lost: null }))
})

const newNote = async () => {
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await screen.findByPlaceholderText('Untitled')
  await waitFor(() => expect(document.querySelector('.cm-editor')).toBeTruthy())
  await new Promise((r) => setTimeout(r, 20)) // loaded
  return EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
}

test('typing held for a locked note is not dropped, and the user is told', async () => {
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  vault.away.push(id) // locked elsewhere, the app not yet told
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  await screen.findByText('Your last typing is kept and will be added when you unlock this note.')
  expect(vault.notes.get(id)!.body).toBe('secret')
})

test('refused typing leaves a message that the reload does not replace', async () => {
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  vault.away.push(id)
  vault.locks.refuse = 'the note is locked'
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  await screen.findByText(/recent typing was not kept/)
  await new Promise((r) => setTimeout(r, 50)) // the reload fails too
  expect(screen.getByRole('alert').textContent).toContain('recent typing was not kept')
})

test('after a lock, Vim cannot paste what was yanked from the locked note', async () => {
  localStorage.setItem('waymark.vim', '1')
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  Vim.handleKey(getCM(view)!, 'y', 'user')
  Vim.handleKey(getCM(view)!, 'y', 'user')
  expect(Vim.getRegisterController().getRegister('"').toString()).toContain('secret')
  vault.away.push(id)
  await emit('waymark://synced')
  await screen.findByText('This note is locked')
  const other = await newNote()
  Vim.handleKey(getCM(other)!, 'p', 'user')
  expect(other.state.doc.toString()).toBe('')
})

test('a lock clears the pictures', async () => {
  vi.stubGlobal('Worker', FakeWorker)
  FakeWorker.all = []
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  await new Promise((r) => setTimeout(r, 50))
  draw('mermaid', 'pie')
  FakeWorker.all[0].answer()
  draw('mermaid', 'gantt')
  expect(cachedDrawing('mermaid', 'pie')).toBeDefined()
  vault.away.push('some note')
  await emit('waymark://synced')
  await waitFor(() => expect(cachedDrawing('mermaid', 'pie')).toBeUndefined())
  expect(FakeWorker.all[0].terminated).toBe(true)
  vi.unstubAllGlobals()
})

test("the palette's Insert Table puts a table into the note, saved as one insertion", async () => {
  render(() => <App />)
  const view = await newNote()
  view.dispatch({ changes: { from: 0, insert: 'intro' }, selection: { anchor: 5 } })
  const note = [...vault.notes.values()][0]
  await waitFor(() => expect(note.body).toBe('intro'))
  vault.sync.calls.length = 0
  fireEvent.keyDown(window, { key: 'k', metaKey: true })
  fireEvent.click(await within(await screen.findByRole('dialog')).findByText('Insert Table'))
  const table = '\n\n|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |'
  await waitFor(() => expect(note.body).toBe('intro' + table))
  expect(vault.sync.calls.filter((c) => c.cmd === 'apply_edit').map((c) => c.args.changes)).toEqual([[{ from: 5, to: 5, insert: table }]])
  expect(view.state.selection.main.head).toBe(9) // in the first header cell
})

const fence = (s: string) => '```mermaid\n' + s + '\n```'
const pictures = () => [...document.querySelectorAll('img.diagram')].map((i) => decodeURIComponent(i.getAttribute('src')!))
/** A note with `body`, open in the only pane. */
const noteWith = async (body: string) => {
  fireEvent.keyDown(window, { key: 'n', metaKey: true })
  await waitFor(() => expect(screen.getByRole('button', { name: 'Markdown source' })).toBeTruthy())
  fireEvent.click(screen.getByRole('button', { name: 'Markdown source' }))
  await new Promise((r) => setTimeout(r, 50))
  const view = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: body } })
  await waitFor(() => expect([...vault.notes.values()].some((n) => n.body === body)).toBe(true), { timeout: 2000 })
}

test('another note opened in the preview is drawn at once, without the last picture', async () => {
  vi.stubGlobal('Worker', FakeWorker)
  FakeWorker.all = []
  const asked = () => FakeWorker.all.flatMap((w) => w.asked.map((a) => a.source))
  render(() => <App />)
  await noteWith(fence('first'))
  fireEvent.input(screen.getByPlaceholderText('Untitled'), { target: { value: 'One' } })
  await noteWith(fence('second'))
  fireEvent.click(screen.getByRole('button', { name: 'Preview' }))
  await waitFor(() => expect(asked()).toContain('second'))
  FakeWorker.all[0].answer()
  await waitFor(() => expect(pictures().join()).toContain('second'))
  fireEvent.click(await library().findByText('One'))
  // Well under the 600 ms that typing waits for.
  await waitFor(() => expect(asked()).toContain('first'), { timeout: 300 })
  expect(pictures()).toEqual([])
  vi.unstubAllGlobals()
})

test('a note locked while its preview waits to draw is not drawn afterwards', async () => {
  vi.stubGlobal('Worker', FakeWorker)
  FakeWorker.all = []
  render(() => <App />)
  await noteWith('text')
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  await screen.findByRole('region', { name: 'Right pane' })
  await new Promise((r) => setTimeout(r, 100))
  const view = EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: '$secret$' } })
  await waitFor(() => expect(document.querySelector('.preview .math')).toBeTruthy())
  vault.away.push([...vault.notes.keys()][0])
  await emit('waymark://synced')
  await waitFor(() => expect(document.querySelector('.preview')).toBeNull())
  await new Promise((r) => setTimeout(r, 700))
  expect(FakeWorker.all.flatMap((w) => w.asked)).toEqual([])
  vi.unstubAllGlobals()
})

test('the version history closes, with its text, when its note locks away', async () => {
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  fireEvent.click(await screen.findByRole('button', { name: 'Version History…' }))
  const dialog = await screen.findByRole('dialog', { name: 'Version History' })
  await within(dialog).findByText('secret')
  vault.away.push(id)
  await emit('waymark://synced')
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Version History' })).toBeNull())
  expect(document.body.textContent).not.toContain('secret')
  expect(screen.queryByRole('button', { name: 'Version History…' })).toBeNull()
  // Unlocking later must not bring it back.
  vault.away.length = 0
  await emit('waymark://synced')
  await screen.findByPlaceholderText('Untitled')
  expect(screen.queryByRole('dialog', { name: 'Version History' })).toBeNull()
})

test('a locked note deleted for good elsewhere leaves nothing on the screen after a lock', async () => {
  localStorage.setItem('waymark.vim', '1')
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  Vim.handleKey(getCM(view)!, 'y', 'user')
  Vim.handleKey(getCM(view)!, 'y', 'user')
  await waitFor(() => expect(vault.notes.get(id)!.body).toBe('secret'))
  vault.notes.get(id)!.meta = { ...vault.notes.get(id)!.meta, locked: true }
  await emit('waymark://synced')
  await screen.findByRole('button', { name: 'Remove Lock' })
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  fireEvent.click(await screen.findByRole('button', { name: 'Version History…' }))
  await within(await screen.findByRole('dialog', { name: 'Version History' })).findByText('secret')
  // The deletion and the emptied Trash arrive in one round: it is never in the Trash here.
  vault.notes.delete(id)
  await emit('waymark://synced')
  await new Promise((r) => setTimeout(r, 50))
  await emit('waymark://synced') // the lock, or the next look at it
  await waitFor(() => expect(screen.queryAllByRole('tab')).toHaveLength(0))
  expect(screen.queryByRole('dialog', { name: 'Version History' })).toBeNull()
  expect(document.body.textContent).not.toContain('secret')
  expect(screen.queryByRole('button', { name: 'Version History…' })).toBeNull()
  const other = await newNote()
  Vim.handleKey(getCM(other)!, 'p', 'user')
  expect(other.state.doc.toString()).toBe('')
})

test('of a locked note deleted for good elsewhere no drawing stays, nor the text its saves go by', async () => {
  vi.stubGlobal('Worker', FakeWorker)
  const forget = vi.spyOn(saves, 'forget')
  render(() => <App />)
  await newNote()
  const id = [...vault.notes.keys()][0]
  vault.notes.get(id)!.meta = { ...vault.notes.get(id)!.meta, locked: true }
  await emit('waymark://synced')
  await screen.findByRole('button', { name: 'Remove Lock' })
  const drawn = draw('inline', 'secret')
  FakeWorker.all[FakeWorker.all.length - 1].answer({ html: 'secret' })
  await drawn
  expect(cachedDrawing('inline', 'secret')).toBeTruthy()
  vault.notes.delete(id)
  await emit('waymark://synced')
  await waitFor(() => expect(screen.queryAllByRole('tab')).toHaveLength(0))
  expect(cachedDrawing('inline', 'secret')).toBeUndefined()
  expect(forget).toHaveBeenCalledWith([id])
  forget.mockRestore()
  vi.unstubAllGlobals()
})

test('a note deleted for good elsewhere while typed in gives one message', async () => {
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  view.dispatch({ changes: { from: 0, insert: 'secret' } })
  await waitFor(() => expect(vault.notes.get(id)!.body).toBe('secret'))
  vault.notes.get(id)!.meta = { ...vault.notes.get(id)!.meta, title: 'Diary', locked: true }
  await emit('waymark://synced')
  await screen.findByRole('button', { name: 'Remove Lock' })
  fireEvent.click(screen.getByRole('button', { name: 'Outline' })) // with the links
  vault.notes.delete(id)
  view.dispatch({ changes: { from: 0, insert: 'more ' } })
  const said = "Couldn't save your last typing: the note was deleted for good."
  await screen.findByText(said)
  await emit('waymark://synced')
  await waitFor(() => expect(screen.queryAllByRole('tab')).toHaveLength(0))
  await new Promise((r) => setTimeout(r, 400)) // the links load a moment after a change
  expect(screen.getAllByRole('alert').map((a) => a.firstChild!.textContent)).toEqual([said])
  for (const word of ['secret', 'Diary', id]) expect(document.body.textContent).not.toContain(word)
})

test('typing in a note from the Trash that is deleted, its file stuck, says the same and stays to be copied', async () => {
  seed('a', { title: 'Old one', trashed: true })
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByText('Old one'))
  await screen.findByPlaceholderText('Untitled')
  await new Promise((r) => setTimeout(r, 50))
  vault.locks.refuse = 'invalid: This note was deleted for good on all devices'
  editor().dispatch({ changes: { from: 0, insert: 'late words' } })
  await screen.findByText("Couldn't save your last typing: the note was deleted for good.")
  await new Promise((r) => setTimeout(r, 50))
  expect(editor().state.doc.toString()).toContain('late words')
})

test('a note deleted for good elsewhere closes without a message, also before the lists say so', async () => {
  render(() => <App />)
  await newNote()
  const id = [...vault.notes.keys()][0]
  const { listNotes } = api
  let answer = () => {}
  fireEvent.click(screen.getByRole('button', { name: 'Outline' }))
  await screen.findByText('No notes link here yet')
  vault.notes.delete(id)
  // The live notes answer last, and late.
  const slow = vi.spyOn(api, 'listNotes').mockImplementation(async (f) => {
    if (!f.trashed) await new Promise<void>((r) => { answer = r })
    return listNotes(f)
  })
  await emit('waymark://synced')
  await new Promise((r) => setTimeout(r, 400))
  expect(screen.queryByRole('alert')).toBeNull()
  answer()
  await waitFor(() => expect(screen.queryAllByRole('tab')).toHaveLength(0))
  expect(screen.queryByRole('alert')).toBeNull()
  slow.mockRestore()
})

test('a note not in the lists yet keeps its tab', async () => {
  render(() => <App />)
  await newNote()
  const id = [...vault.notes.keys()][0]
  // The lists were read before the note was made.
  const { meta } = vault.notes.get(id)!
  vault.notes.get(id)!.meta = { ...meta, trashed: undefined as unknown as boolean }
  await emit('waymark://synced')
  await new Promise((r) => setTimeout(r, 50))
  await emit('waymark://synced')
  await new Promise((r) => setTimeout(r, 50))
  expect(screen.getByRole('tab')).toBeTruthy()
})

test('typing in the open note does not ask for its mentions again', async () => {
  render(() => <App />)
  const view = await newNote()
  const asked = () => vault.sync.calls.filter((c) => c.cmd === 'unlinked_mentions').length
  fireEvent.click(screen.getByRole('button', { name: 'Outline' }))
  await screen.findByText('No notes link here yet')
  view.dispatch({ changes: { from: 0, insert: 'hello' } })
  await new Promise((r) => setTimeout(r, 900))
  expect(asked()).toBe(1)
  await emit('waymark://synced') // another note may have changed
  await waitFor(() => expect(asked()).toBe(2))
})

test('restoring from the palette puts the old text in the editor as one change that can be undone', async () => {
  render(() => <App />)
  const view = await newNote()
  const id = [...vault.notes.keys()][0]
  view.dispatch({ changes: { from: 0, insert: 'new text' } })
  vault.older.set(id, 'old text')
  await new Promise((r) => setTimeout(r, 600)) // past the time in which the editor's undo joins changes
  fireEvent.keyDown(window, { key: 'k', metaKey: true })
  fireEvent.click(within(await screen.findByRole('dialog', { name: 'Command palette' })).getByText('Version History…'))
  const dialog = within(await screen.findByRole('dialog', { name: 'Version History' }))
  fireEvent.click((await dialog.findAllByRole('button', { name: /You/ }))[1])
  const restore = dialog.getByRole('button', { name: 'Restore This Version' }) as HTMLButtonElement
  await waitFor(() => expect(restore.disabled).toBe(false))
  fireEvent.click(restore)
  await waitFor(() => expect(view.state.doc.toString()).toBe('old text'))
  expect(screen.queryByRole('dialog', { name: 'Version History' })).toBeNull()
  fireEvent.keyDown(view.contentDOM, { key: 'z', code: 'KeyZ', ctrlKey: true })
  expect(view.state.doc.toString()).toBe('new text')
})

test('a change to another note leaves an open history alone', async () => {
  render(() => <App />)
  await newNote()
  const other = [...vault.notes.keys()][0]
  await newNote()
  const reads = () => vault.sync.calls.filter((c) => c.cmd === 'history').length
  fireEvent.click(await screen.findByRole('button', { name: 'Version History…' }))
  await within(await screen.findByRole('dialog', { name: 'Version History' })).findByText(/1 version/)
  await new Promise((r) => setTimeout(r, 50))
  const before = reads()
  const n = vault.notes.get(other)!
  n.meta = { ...n.meta, title: 'Elsewhere', updatedAt: Date.now() + 60_000 }
  await emit('waymark://synced')
  await library().findByText('Elsewhere')
  await new Promise((r) => setTimeout(r, 50))
  expect(reads()).toBe(before)
})

const calls = (cmd: string) => vault.sync.calls.filter((c) => c.cmd === cmd)
const panel = () => within(screen.getByRole('complementary', { name: 'Note details' }))
const notebookRow = (name: string) => library().getByText(name, { selector: 'button.row span' }).closest('button')!
const editor = () => EditorView.findFromDOM(document.querySelector('.cm-editor') as HTMLElement)!
const title = () => screen.getByPlaceholderText('Untitled') as HTMLInputElement
/** A note that is in the vault before the app starts. */
const seed = (id: string, over: Partial<NoteMeta> = {}, body = '') => {
  vault.notes.set(id, { body, meta: { id, title: id, notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 1, ...over } })
}
const palette = async (label: string) => {
  fireEvent.keyDown(window, { key: 'k', metaKey: true })
  fireEvent.click(await within(await screen.findByRole('dialog', { name: 'Command palette' })).findByText(label))
}
const today = (over: Partial<KeyboardEventInit> = {}, target: Element | Window = window) =>
  fireEvent.keyDown(target, { key: 'D', code: 'KeyD', keyCode: 68, ctrlKey: true, shiftKey: true, ...over })

test('Make Template takes the note out of its notebook and the footer count, and back', async () => {
  render(() => <App />)
  fireEvent.click(await screen.findByLabelText('New notebook'))
  await typeName('Work')
  fireEvent.click(await library().findByLabelText('New note in Work'))
  await screen.findByPlaceholderText('Untitled')
  await screen.findByText('1 notes')
  const loads = calls('list_notes').length
  fireEvent.click(await panel().findByText('Make Template'))
  // No sync is needed: tree, count, pane and panel follow the answer.
  await screen.findByText('0 notes')
  await waitFor(() => expect(calls('list_notes').length).toBeGreaterThan(loads))
  expect(notebookRow('Work').textContent).toBe('▾Work')
  expect(screen.getByRole('button', { name: /^Templates/ }).textContent).toBe('▾Templates1')
  expect(screen.getByRole('note').textContent).toContain('This is a template. New notes made from it copy its text, tags and status, and fill in {{date}}, {{time}}, {{title}} and {{cursor}}.')
  expect(panel().queryByText('Lock Note')).toBeNull()
  fireEvent.keyDown(window, { key: 'r', code: 'KeyR', metaKey: true, shiftKey: true })
  expect(screen.queryByRole('dialog')).toBeNull()
  fireEvent.click(panel().getByText('Stop Using as Template'))
  await screen.findByText('1 notes')
  expect(screen.queryByRole('note')).toBeNull()
  await waitFor(() => expect(notebookRow('Work').textContent).toBe('▾Work1'))
})

test('a template has chips, and no links under its outline', async () => {
  render(() => <App />)
  const view = await newNote()
  view.dispatch({ changes: { from: 0, insert: '{{date}} {{date:X}}' } })
  expect(view.dom.querySelector('.cm-placeholder')).toBeNull()
  fireEvent.click(panel().getByText('Make Template'))
  await waitFor(() => expect([...view.dom.querySelectorAll('.cm-placeholder')].map((e) => e.textContent)).toEqual(['{{date}}']))
  fireEvent.click(screen.getByRole('button', { name: 'Outline' }))
  await new Promise((r) => setTimeout(r, 400))
  expect(calls('backlinks')).toEqual([])
  expect(screen.queryByText('No notes link here yet')).toBeNull()
})

test('New Note from This saves the held typing first, and puts the cursor where the template says', async () => {
  render(() => <App />)
  fireEvent.click(await screen.findByLabelText('New notebook'))
  await typeName('Work')
  fireEvent.click(await library().findByLabelText('New note in Work'))
  await waitFor(() => expect(editor()).toBeTruthy())
  await new Promise((r) => setTimeout(r, 20))
  fireEvent.click(panel().getByText('Make Template'))
  const fromThis = await screen.findByRole('button', { name: 'New Note from This' })
  editor().dispatch({ changes: { from: 0, insert: 'Bug: {{cursor}}\nSteps' } })
  fireEvent.click(fromThis)
  await waitFor(() => expect(editor().state.doc.toString()).toBe('Bug: \nSteps'))
  const order = vault.sync.calls.map((c) => c.cmd).filter((c) => c === 'apply_edit' || c === 'new_from_template')
  expect(order).toEqual(['apply_edit', 'new_from_template'])
  expect(calls('new_from_template')[0].args).toMatchObject({ notebookId: null, title: null })
  await waitFor(() => expect(document.activeElement).toBe(title()))
  expect(editor().state.selection.main.head).toBe(5)
  expect(screen.queryByRole('note')).toBeNull()
})

test('without {{cursor}} the cursor goes to the end, also in a pane that shows the preview', async () => {
  localStorage.setItem('waymark.mode.p1', 'preview')
  seed('t1', { title: 'Log', template: true }, 'one\ntwo')
  render(() => <App />)
  await palette('New Note from Template: Log')
  await waitFor(() => expect(editor().state.doc.toString()).toBe('one\ntwo'))
  await waitFor(() => expect(editor().state.selection.main.head).toBe(7))
  expect(screen.getByLabelText('Markdown source').getAttribute('aria-pressed')).toBe('true')
})

test("Ctrl+Shift+D opens today's note once, also with Vim on, and not with Alt", async () => {
  localStorage.setItem('waymark.vim', '1')
  render(() => <App />)
  const view = await newNote()
  today({ altKey: true })
  expect(calls('daily_note')).toEqual([])
  today({}, view.contentDOM)
  await waitFor(() => expect(screen.getByRole('tab', { selected: true }).textContent).toMatch(/^\d{4}-\d\d-\d\d/))
  expect(calls('daily_note')).toHaveLength(1)
})

test("Today's Note pressed twice quickly makes one note and opens it", async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  today()
  today()
  await screen.findByRole('tab', { selected: true })
  expect(calls('daily_note')).toHaveLength(1)
  expect(vault.notes.size).toBe(1)
})

test('the cursor of a template goes into its cell of a table, also with Windows line ends', async () => {
  const sheet = ['Intro', '', '| Day | What |', '| --- | --- |', '| x | {{cursor}} |', 'end']
  for (const end of ['\n', '\r\n']) {
    seed('t1', { title: 'Sheet', template: true }, sheet.join(end))
    vault.daily.template = 't1'
    const { unmount } = render(() => <App />)
    await library().findByText('Sheet')
    today()
    await waitFor(() => expect(editor().state.doc.toString()).toContain('| x |  |'))
    await waitFor(() => expect(editor().state.selection.main.head).toBe(editor().state.doc.toString().indexOf('| x |  |') + 6))
    unmount()
    vault.notes.clear()
  }
})

test("today's note from the daily template has the cursor in the text", async () => {
  vault.daily.template = 't1'
  seed('t1', { title: 'Daily', template: true }, 'Done: {{cursor}}\nNext:')
  render(() => <App />)
  await palette("Today's Note")
  await waitFor(() => expect(editor().state.doc.toString()).toBe('Done: \nNext:'))
  await waitFor(() => expect(editor().state.selection.main.head).toBe(6))
  expect(editor().contentDOM.contains(document.activeElement)).toBe(true)
})

test('an answer that comes after the person opened another note does not take over', async () => {
  seed('other', { title: 'Other' })
  render(() => <App />)
  await library().findByText('Unfiled')
  today()
  fireEvent.click(library().getByText('Unfiled'))
  fireEvent.click(library().getByText('Other'))
  await new Promise((r) => setTimeout(r, 50))
  expect(screen.getByRole('tab', { selected: true }).textContent).toContain('Other')
  expect(screen.getAllByRole('tab')).toHaveLength(1)
  // It is made all the same, and listed.
  expect(vault.notes.size).toBe(2)
  await waitFor(() => expect(screen.getByText('2 notes')).toBeTruthy())
})

test('the + of Templates makes an empty template with its title ready', async () => {
  render(() => <App />)
  fireEvent.click(await library().findByRole('button', { name: /^Templates/ }))
  fireEvent.click(library().getByLabelText('New Template'))
  await screen.findByRole('note')
  await waitFor(() => expect(document.activeElement).toBe(title()))
  expect([...vault.notes.values()].map((n) => [n.meta.template, n.meta.notebookId])).toEqual([[true, null]])
  expect(screen.getByText('0 notes')).toBeTruthy()
})

test('with a template open, Ctrl+N makes an unfiled note', async () => {
  seed('t1', { title: 'Bug report', template: true, notebookId: 'b1' })
  render(() => <App />)
  fireEvent.click(await library().findByRole('button', { name: /^Templates/ }))
  fireEvent.click(await library().findByText('Bug report', { selector: 'button.row span' }))
  await screen.findByRole('note')
  fireEvent.keyDown(window, { key: 'n', ctrlKey: true })
  await waitFor(() => expect(calls('create_note')[0]?.args).toEqual({ notebookId: null }))
})

test('[[ with nothing typed offers no template', async () => {
  seed('t1', { title: 'Bug report', template: true })
  seed('n1', { title: 'Plain' })
  render(() => <App />)
  const view = await newNote()
  view.focus()
  view.dispatch({ changes: { from: 0, insert: '[[' }, selection: { anchor: 2 }, userEvent: 'input.type' })
  await waitFor(() => expect(document.querySelector('.cm-tooltip-autocomplete')).toBeTruthy(), { timeout: 2000 })
  const offered = document.querySelector('.cm-tooltip-autocomplete')!.textContent
  expect(offered).toContain('Plain')
  expect(offered).not.toContain('Bug report')
})

test('the daily template is chosen in the tree and read again after a sync', async () => {
  seed('t1', { title: 'Daily log', template: true })
  render(() => <App />)
  fireEvent.click(await library().findByRole('button', { name: /^Templates/ }))
  const picker = library().getByLabelText('Daily note template') as HTMLSelectElement
  await within(picker).findByText('Daily log')
  fireEvent.change(picker, { target: { value: 't1' } })
  await waitFor(() => expect(vault.daily.template).toBe('t1'))
  expect(picker.value).toBe('t1')
  vault.daily.template = null // another device chose Blank
  await emit('waymark://synced')
  await waitFor(() => expect(picker.value).toBe(''))
})

test('one click opens a note in the Trash and it stays open, also when another is restored', async () => {
  seed('a', { title: 'Old one', trashed: true })
  seed('b', { title: 'Old two', trashed: true })
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByText('Old one'))
  await screen.findByPlaceholderText('Untitled')
  await new Promise((r) => setTimeout(r, 50))
  expect(screen.getByRole('tab', { selected: true }).textContent).toContain('Old one')
  fireEvent.click(library().getByLabelText('Restore Old two'))
  await screen.findByText('1 notes')
  expect(screen.getByRole('tab', { selected: true }).textContent).toContain('Old one')
})

/** A Work notebook whose new, ordinary note is the open one. */
const inWork = async () => {
  fireEvent.click(await screen.findByLabelText('New notebook'))
  await typeName('Work')
  fireEvent.click(await library().findByLabelText('New note in Work'))
  await waitFor(() => expect(editor()).toBeTruthy())
  await new Promise((r) => setTimeout(r, 20))
}
const tab = () => screen.getByRole('tab', { selected: true })

test("the open note's notebook is not a choice for a template's note or for today's", async () => {
  seed('t1', { title: 'Therapy', template: true })
  render(() => <App />)
  await inWork()
  await palette('New Note from Template: Therapy')
  await waitFor(() => expect(calls('new_from_template')).toHaveLength(1))
  await new Promise((r) => setTimeout(r, 50))
  fireEvent.click(library().getByText('Work', { selector: 'button.row span' }))
  fireEvent.change(library().getByLabelText('New note, or from a template'), { target: { value: 'from:t1' } })
  await waitFor(() => expect(calls('new_from_template')).toHaveLength(2))
  fireEvent.click(await library().findByLabelText('New note in Work'))
  await waitFor(() => expect(calls('create_note')).toHaveLength(2))
  await new Promise((r) => setTimeout(r, 50))
  today()
  await waitFor(() => expect(calls('daily_note')).toHaveLength(1))
  expect([...calls('new_from_template'), ...calls('daily_note')].map((c) => c.args.notebookId)).toEqual([null, null, null])
})

test("Today's Note pressed right after Ctrl+N is the one that opens", async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  fireEvent.keyDown(window, { key: 'n', ctrlKey: true })
  today()
  await new Promise((r) => setTimeout(r, 50))
  expect(tab().textContent).toMatch(/^\d{4}-\d\d-\d\d/)
})

test('choosing another list while an answer is on its way keeps it shut', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  today()
  fireEvent.click(screen.getByLabelText('Trash'))
  await new Promise((r) => setTimeout(r, 50))
  expect(screen.queryByRole('tab')).toBeNull()
  expect(screen.getByLabelText('Trash').getAttribute('aria-pressed')).toBe('true')
})

test('a late answer does not take the focus from the other pane', async () => {
  seed('t1', { title: 'Log', template: true })
  render(() => <App />)
  await newNote()
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  const right = await screen.findByRole('region', { name: 'Right pane' })
  fireEvent.mouseDown(screen.getByRole('region', { name: 'Left pane' }))
  await palette('New Note from Template: Log')
  fireEvent.mouseDown(right)
  await new Promise((r) => setTimeout(r, 50))
  expect(calls('new_from_template')).toHaveLength(1)
  expect(screen.queryByRole('tab', { name: /Log/ })).toBeNull()
  expect(screen.getAllByRole('tab').map((t) => t.textContent)).toEqual(['Untitled×', 'Untitled×'])
})

test('two quick presses on New Note from This make one note', async () => {
  seed('t1', { title: 'Log', template: true })
  render(() => <App />)
  fireEvent.click(await library().findByRole('button', { name: /^Templates/ }))
  fireEvent.click(await library().findByText('Log', { selector: 'button.row span' }))
  const fromThis = await screen.findByRole('button', { name: 'New Note from This' })
  fireEvent.click(fromThis)
  fireEvent.click(fromThis)
  await new Promise((r) => setTimeout(r, 50))
  expect(calls('new_from_template')).toHaveLength(1)
  expect(screen.getAllByRole('tab')).toHaveLength(2)
})

test('a template in the Trash has no banner; restored, it has one, its button and Stop Using as Template at once', async () => {
  seed('t1', { title: 'Log', template: true, trashed: true })
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByText('Log'))
  await waitFor(() => expect(title().value).toBe('Log'))
  expect(screen.queryByRole('note')).toBeNull()
  fireEvent.click(library().getByLabelText('Restore Log'))
  expect(await screen.findByRole('button', { name: 'New Note from This' })).toBeTruthy()
  expect(screen.getByRole('note').textContent).toContain('This is a template.')
  expect(panel().getByText('Stop Using as Template')).toBeTruthy()
})

test("Ctrl+Shift+D closes the palette, so that typing doesn't go on behind it", async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  fireEvent.keyDown(window, { key: 'k', ctrlKey: true })
  await screen.findByRole('dialog', { name: 'Command palette' })
  today()
  await screen.findByRole('tab', { selected: true })
  expect(screen.queryByRole('dialog', { name: 'Command palette' })).toBeNull()
})

test('no global key acts behind an open dialog, and the dialog stays', async () => {
  render(() => <App />)
  await newNote()
  const made = () => calls('create_note').length + calls('daily_note').length
  const before = made()
  const keys = () => {
    today()
    today({ altKey: true })
    for (const key of ['n', 'k', 'w', '\\']) expect(fireEvent.keyDown(window, { key, ctrlKey: true }), key).toBe(false)
    fireEvent.keyDown(window, { key: 'R', code: 'KeyR', ctrlKey: true, shiftKey: true })
  }
  const behind = async (name: string) => {
    keys()
    await new Promise((r) => setTimeout(r, 50))
    expect(made()).toBe(before)
    expect(screen.getAllByRole('dialog').map((d) => d.getAttribute('aria-label'))).toEqual([name])
    expect(screen.getAllByRole('tab')).toHaveLength(1)
    // What the dialog's own fields do with a key is left alone.
    expect(fireEvent.keyDown(window, { key: 'v', ctrlKey: true })).toBe(true)
  }
  fireEvent.click(screen.getByLabelText('Sync settings'))
  await screen.findByRole('dialog', { name: 'Sync' })
  await behind('Sync')
  cleanup()
  render(() => <App />)
  await newNote()
  fireEvent.keyDown(window, { key: 'R', code: 'KeyR', ctrlKey: true, shiftKey: true })
  await screen.findByRole('dialog', { name: 'Remind Me' })
  const again = made()
  keys()
  await new Promise((r) => setTimeout(r, 50))
  expect(made()).toBe(again)
  expect(screen.getAllByRole('dialog')).toHaveLength(1)
})

test('a note opened from the Trash loses its tab when another device deletes it for good', async () => {
  seed('a', { title: 'Old one', trashed: true })
  seed('b', { title: 'Old two', trashed: true })
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByText('Old one'))
  await screen.findByPlaceholderText('Untitled')
  fireEvent.click(library().getByText('Old two'))
  await waitFor(() => expect(screen.getAllByRole('tab')).toHaveLength(2))
  await new Promise((r) => setTimeout(r, 50))
  vault.notes.delete('a')
  await emit('waymark://synced')
  await waitFor(() => expect(screen.getAllByRole('tab').map((t) => t.textContent)).toEqual(['Old two×']))
})

test('an Empty Trash that fails for one note shows what is left, and closes the tabs of the others', async () => {
  for (const id of ['a', 'b', 'c']) seed(id, { title: `Old ${id}`, trashed: true })
  vault.stuck.add('b')
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Trash'))
  for (const id of ['a', 'b']) fireEvent.click(await library().findByText(`Old ${id}`))
  await waitFor(() => expect(screen.getAllByRole('tab')).toHaveLength(2))
  const empty = () => { fireEvent.click(library().getByText('Empty Trash')); fireEvent.click(library().getByText('Empty')) }
  empty()
  expect((await screen.findByRole('alert')).textContent).toContain('The file is in use')
  await waitFor(() => expect(library().queryByText('Old a')).toBeNull())
  expect(library().queryByText('Old c')).toBeNull()
  expect(library().getByText('Old b')).toBeTruthy()
  await waitFor(() => expect(screen.getAllByRole('tab').map((t) => t.textContent)).toEqual(['Old b×']))
  vault.stuck.clear()
  empty()
  await waitFor(() => expect(screen.queryByRole('tab')).toBeNull())
  expect(library().queryByText('Old b')).toBeNull()
})

test("a template's title is selected in the new note, so that typing replaces it; an ordinary note's isn't", async () => {
  seed('t1', { title: 'Meeting', template: true }, 'Agenda')
  render(() => <App />)
  await palette('New Note from Template: Meeting')
  await waitFor(() => expect(document.activeElement).toBe(title()))
  expect([title().value, title().selectionStart, title().selectionEnd]).toEqual(['Meeting', 0, 7])
  await newNote()
  expect(document.activeElement).not.toBe(title())
})
