// @vitest-environment jsdom
import { emit } from '@tauri-apps/api/event'
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest'
import App from './App'
import { EditorView } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import { cachedDrawing, draw } from './lib/diagrams'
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
  vault.locks.refuse = true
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
