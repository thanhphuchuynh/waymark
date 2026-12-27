// @vitest-environment jsdom
import { emit } from '@tauri-apps/api/event'
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest'
import App from './App'
import { PANE_EVENT } from './components/EditorPane'
import { api, serverLine, type NoteMeta } from './api'
import { isolateHistory } from '@codemirror/commands'
import { EditorView } from '@codemirror/view'
import { getCM, Vim } from '@replit/codemirror-vim'
import { cachedDrawing, draw } from './lib/diagrams'
import { loadSettings, updateSettings } from './lib/settings'
import { saves } from './lib/saves'
import { formatKeys, keysOf, SHORTCUTS } from './lib/shortcuts'
import { installFakeVault } from './test/fakeVault'
import { FakeWorker } from './test/fakeWorker'

beforeAll(() => {
  // CodeMirror measures layout; jsdom has no layout engine.
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
let vault: ReturnType<typeof installFakeVault>
// Room for two panes and both panels; at jsdom's own 1024 a split hides the info panel.
beforeEach(async () => { localStorage.clear(); Object.assign(window, { innerWidth: 1400 }); vault = installFakeVault(); await loadSettings() })
// The app unlistens through promises after it is removed; the mocks must outlive them.
afterEach(async () => { cleanup(); await new Promise(r => setTimeout(r)); clearMocks(); vi.restoreAllMocks() })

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

test('closing during an import writes its log first', async () => {
  vault.sync.pickedFolder = '/notes'
  let answer!: (made: unknown) => void
  const look = (i: number) => ({ kind: 'created', noteId: `n${i}`, issues: [{ noteTitle: `Note ${i}`, message: 'Tag not found: x', noteId: `n${i}` }] })
  vault.imports.one = (i) => (i < 2 ? look(i) : new Promise((r) => { answer = r }))
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  await screen.findByText('Local only')
  await palette('Import Notes…')
  fireEvent.click(await screen.findByRole('radio', { name: 'Markdown files' }))
  fireEvent.click(screen.getByText('Choose Folder…'))
  const start = await screen.findByText<HTMLButtonElement>('Import 3 Notes')
  await waitFor(() => expect(start.disabled).toBe(false))
  fireEvent.click(start)
  await screen.findByText('2 of 3 notes')
  await emit('waymark://quit')
  await new Promise((r) => setTimeout(r, 20))
  expect(calls('quit_ready')).toEqual([])
  answer(look(2))
  await waitFor(() => expect(calls('quit_ready').map((c) => c.args)).toEqual([{ lost: null }]))
  const cmds = vault.sync.calls.map((c) => c.cmd)
  expect(cmds.indexOf('import_log')).toBeLessThan(cmds.indexOf('quit_ready'))
  expect(calls('import_log').map((c) => [c.args.created, c.args.issues.length])).toEqual([[3, 3]])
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
  await updateSettings({ editor: { vim: true } })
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
  await updateSettings({ editor: { vim: true } })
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
  await updateSettings({ editor: { vim: true } })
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

test('behind a dialog too the cursor goes into the cell, with Windows line ends, and Tab goes on from there', async () => {
  vault.daily.template = 't1'
  seed('t1', { title: 'Sheet', template: true }, ['Intro', '', '| Day | What |', '| --- | --- |', '| {{cursor}} | x |', 'end'].join('\r\n'))
  render(() => <App />)
  await library().findByText('Sheet')
  today()
  pressKeys('Mod-,')
  await waitFor(() => expect(editor()?.state.doc.toString()).toContain('|  | x |'))
  await pause()
  expect(dialogs()).toEqual(['Settings'])
  const at = () => editor().state.doc.toString().slice(0, editor().state.selection.main.head).split('\n').pop()
  expect(at()).toBe('| ')
  esc()
  await waitFor(() => expect(document.activeElement).toBe(editor().contentDOM))
  editor().dispatch(editor().state.replaceSelection('Monday'))
  fireEvent.keyDown(editor().contentDOM, { key: 'Tab', keyCode: 9 })
  expect(at()).toMatch(/^\| Monday +\| x$/)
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

test.each([['a dialog', 'Mod-,', 'Settings'], ['the palette', 'Mod-k', 'Command palette']])('{{cursor}} keeps its place when %s is open while the note loads', async (_, keys, name) => {
  localStorage.setItem('waymark.mode.p1', 'preview')
  vault.daily.template = 't1'
  seed('t1', { title: 'Daily', template: true }, 'Done: {{cursor}}\nNext:')
  render(() => <App />)
  const button = await library().findByLabelText('New notebook')
  button.focus()
  today({}, button)
  pressKeys(keys, button)
  await waitFor(() => expect(editor()?.state.doc.toString()).toBe('Done: \nNext:'))
  await pause()
  expect(editor().state.selection.main.head).toBe(6)
  // It takes nothing else: not the keyboard, and the preview stays one.
  expect(dialogs()).toEqual([name])
  expect(inDialog()).toBe(true)
  expect(screen.getByLabelText('Markdown source').getAttribute('aria-pressed')).toBe('false')
  // Made last, it has the keyboard afterwards, not the button from before.
  esc()
  expect(document.activeElement!.closest('section')?.getAttribute('aria-label')).toBe('Left pane')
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

test('the daily template is chosen in Settings and read again after a sync', async () => {
  seed('t1', { title: 'Daily log', template: true })
  render(() => <App />)
  fireEvent.click(screen.getByLabelText('Settings'))
  const picker = await screen.findByLabelText('Daily note template') as HTMLSelectElement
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

/** Presses a shortcut as the table writes it. */
const pressKeys = (keys: string, target: Element | Window = window) => {
  const mods = keys.split('-')
  const key = mods.pop()!
  const code = /\d/.test(key) ? `Digit${key}` : /[a-z]/.test(key) ? `Key${key.toUpperCase()}` : ''
  return fireEvent.keyDown(target, { key, code, ctrlKey: true, shiftKey: mods.includes('Shift'), altKey: mods.includes('Alt') })
}
const dialogs = () => screen.queryAllByRole('dialog').map((d) => d.getAttribute('aria-label'))
const esc = () => fireEvent.keyDown(document.activeElement!, { key: 'Escape' })

test.each<[string, () => unknown]>([
  ['Settings', () => pressKeys('Mod-,')],
  ['Keyboard shortcuts', () => pressKeys('Mod-/')],
  ['Remind Me', () => pressKeys('Mod-Shift-r')],
  ['Version History', () => palette('Version History…')],
])('no global key acts behind %s, and the dialog stays', async (name, open) => {
  seed('a', { title: 'One' })
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('One')
  await open()
  await screen.findByRole('dialog', { name })
  const all = () => [dialogs(), tabs(), tabs('Right pane'), panels(), document.querySelectorAll('article').length, calls('create_note').length + calls('daily_note').length]
  const before = all()
  for (const { id, keys } of SHORTCUTS) if (id) for (const k of keys) expect(pressKeys(k), k).toBe(false)
  await pause()
  expect(all()).toEqual(before)
  expect(dialogs()).toEqual([name])
  // What the dialog's own fields do with a key is left alone.
  expect(press('v')).toBe(true)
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

const editors = () => screen.getAllByRole('region').map((r) => r.querySelector<HTMLElement>('.cm-editor')).filter((e) => !!e).map((e) => EditorView.findFromDOM(e)!)

test('Vim is switched for both panes with one press, and saved', async () => {
  render(() => <App />)
  await newNote()
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  await waitFor(() => expect(editors()).toHaveLength(2))
  fireEvent.click(screen.getByRole('button', { name: 'Vim off' }))
  expect(editors().map((v) => !!getCM(v)?.state.vim)).toEqual([true, true])
  expect(vault.settings.value.editor.vim).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: /^Vim/ }))
  expect(editors().map((v) => !!getCM(v)?.state.vim)).toEqual([false, false])
  expect(screen.getByRole('button', { name: 'Vim off' })).toBeTruthy()
})

test('the settings notice shows in the banner', async () => {
  vault.settings.notice = "Waymark couldn't read settings.json."
  await loadSettings()
  render(() => <App />)
  expect((await screen.findByRole('alert')).textContent).toContain("couldn't read settings.json")
  fireEvent.click(screen.getByText('Dismiss'))
  vault.settings.refuse = true
  fireEvent.click(screen.getByRole('button', { name: 'Vim off' }))
  await waitFor(() => expect(screen.getByRole('alert').textContent).toContain("Couldn't save your settings: disk full"))
  // The same failure again is told again.
  fireEvent.click(screen.getByText('Dismiss'))
  fireEvent.click(screen.getByRole('button', { name: /^Vim/ }))
  await screen.findByRole('alert')
})

test('the pane events act on the focused pane only', async () => {
  render(() => <App />)
  await newNote()
  fireEvent.click(screen.getByLabelText('Open in split pane'))
  const left = screen.getByRole('region', { name: 'Left pane' })
  const right = await screen.findByRole('region', { name: 'Right pane' })
  const article = (pane: HTMLElement) => pane.querySelector('article')
  const send = (detail: 'preview' | 'focus') => window.dispatchEvent(new CustomEvent(PANE_EVENT, { detail }))
  await waitFor(() => expect(article(right)).toBeTruthy())

  send('focus')
  expect(document.activeElement).toBe(article(right))
  send('preview')
  expect(article(right)).toBeNull()
  expect(article(left)).toBeNull()
  ;(document.activeElement as HTMLElement).blur()
  send('focus')
  await waitFor(() => expect(right.contains(document.activeElement)).toBe(true)) // once its note is loaded
  expect(document.activeElement?.classList.contains('cm-content')).toBe(true)

  fireEvent.mouseDown(left)
  send('preview')
  expect(article(left)).toBeTruthy()
  expect(article(right)).toBeNull()
})

test("a settings notice doesn't replace the message about lost typing", async () => {
  render(() => <App />)
  const view = await newNote()
  vault.locks.refuse = 'the note is locked'
  view.dispatch({ changes: { from: 0, insert: 'lost' } })
  await screen.findByText(/recent typing was not kept/, {}, { timeout: 3000 })
  vault.settings.refuse = true
  fireEvent.click(screen.getByRole('button', { name: 'Vim off' }))
  await screen.findByText(/Couldn't save your settings/)
  expect(screen.getByText(/recent typing was not kept/)).toBeTruthy()
  vault.settings.refuse = false
  fireEvent.click(screen.getByRole('button', { name: /^Vim/ }))
  await waitFor(() => expect(screen.queryByText(/Couldn't save your settings/)).toBeNull())
  expect(screen.getByText(/recent typing was not kept/)).toBeTruthy()
})

const press = (key: string, target: Element | Window = window, over: Partial<KeyboardEventInit> = {}) =>
  fireEvent.keyDown(target, { key, code: `Key${key.toUpperCase()}`, keyCode: key.toUpperCase().charCodeAt(0), ctrlKey: true, ...over })
const pause = () => new Promise((r) => setTimeout(r, 50))
const tabs = (pane = 'Left pane') => within(screen.getByRole('region', { name: pane })).queryAllByRole('tab').map((t) => t.textContent!.replace('×', ''))
const openPalette = () => screen.queryByRole('dialog', { name: 'Command palette' })
/** Opens these notes, in this order, in the pane that has the focus. */
const openAll = async (...names: string[]) => {
  if (!library().queryByText(names[0])) fireEvent.click(await library().findByText('Unfiled'))
  for (const name of names) fireEvent.click(await library().findByText(name, { selector: 'button.row span' }))
  await pause()
}

test("with Vim on, the editor keeps Vim's keys", async () => {
  await updateSettings({ editor: { vim: true } })
  render(() => <App />)
  const view = await newNote()
  view.dispatch({ changes: { from: 0, insert: 'two words' } })
  for (const insert of [false, true]) {
    if (insert) press('i', view.contentDOM, { ctrlKey: false })
    view.dispatch({ selection: { anchor: 9 } })
    expect(!!getCM(view)!.state.vim!.insertMode).toBe(insert)
    for (const key of ['w', 'n', 'p']) expect(press(key, view.contentDOM), key).toBe(false)
    await pause()
    expect(tabs()).toHaveLength(1)
    expect(calls('create_note')).toHaveLength(1)
    expect(openPalette()).toBeNull()
  }
  expect(view.state.doc.toString()).toBe('two ') // Ctrl+W while inserting
  // Vim has no use for this one.
  press('k', view.contentDOM)
  expect(openPalette()).toBeTruthy()
  press('k')
  expect(openPalette()).toBeNull()

  press('p', title())
  expect(openPalette()).toBeTruthy()
  press('p')
  press('n', title())
  await waitFor(() => expect(tabs()).toHaveLength(2))
  press('w', title())
  expect(tabs()).toHaveLength(1)
})

test('on a Mac, ⌘ is ours also with Vim on', async () => {
  await updateSettings({ editor: { vim: true } })
  render(() => <App />)
  const view = await newNote()
  press('w', view.contentDOM, { ctrlKey: false, metaKey: true })
  expect(tabs()).toHaveLength(0)
})

test('behind a dialog, Vim gets none of our keys', async () => {
  await updateSettings({ editor: { vim: true } })
  render(() => <App />)
  const view = await newNote()
  view.dispatch({ changes: { from: 0, insert: 'two words' }, selection: { anchor: 9 } })
  press('i', view.contentDOM, { ctrlKey: false })
  fireEvent.click(screen.getByLabelText('Sync settings'))
  await screen.findByRole('dialog', { name: 'Settings' })
  expect(press('w', view.contentDOM)).toBe(false)
  expect(view.state.doc.toString()).toBe('two words')
})

test('one press does one thing', async () => {
  seed('a', { title: 'One' })
  seed('b', { title: 'Two' }, '    indented')
  render(() => <App />)
  await openAll('One', 'Two')
  expect(tab().textContent).toBe('Two×')
  editor().focus()
  expect(press('[', editor().contentDOM, { code: 'BracketLeft', keyCode: 219 })).toBe(false)
  expect(tab().textContent).toBe('One×')
  await pause()
  expect(vault.notes.get('b')!.body).toBe('    indented')
  // And round again, both ways.
  press('[')
  expect(tab().textContent).toBe('Two×')
  press(']')
  expect(tab().textContent).toBe('One×')
})

test('Ctrl+S saves typing at once', async () => {
  render(() => <App />)
  const view = await newNote()
  view.dispatch({ changes: { from: 0, insert: 'typed' } })
  expect(press('s', view.contentDOM)).toBe(false)
  for (let i = 0; i < 20; i++) await null // no timer runs between these
  expect([...vault.notes.values()][0].body).toBe('typed')
})

test("Ctrl+1 and Ctrl+2 move the focus; Ctrl+E flips that pane's view", async () => {
  render(() => <App />)
  await newNote()
  const digit = (n: string) => press(n, window, { code: `Digit${n}` })
  const left = () => screen.getByRole('region', { name: 'Left pane' })
  const right = () => screen.getByRole('region', { name: 'Right pane' })
  digit('2') // no such pane yet
  press('n')
  await waitFor(() => expect(tabs()).toHaveLength(2))
  press('\\', window, { code: 'Backslash' })
  await waitFor(() => expect(right().querySelector('article')).toBeTruthy())
  digit('1')
  await waitFor(() => expect(document.activeElement).toBe(left().querySelector('.cm-content'))) // once its note is loaded
  digit('2')
  expect(document.activeElement).toBe(right().querySelector('article'))

  press('e')
  expect(right().querySelector('article')).toBeNull()
  expect(document.activeElement).toBe(right().querySelector('.cm-content'))
  press('e')
  // The arrow keys scroll it.
  expect(document.activeElement).toBe(right().querySelector('article'))
  expect(left().querySelector('article')).toBeNull()
  digit('1')
  press('e')
  expect(document.activeElement).toBe(left().querySelector('article'))
})

test('Ctrl+1 to an empty pane takes the keyboard out of the other', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  press('\\', window, { code: 'Backslash' })
  await newNote()
  expect([tabs(), tabs('Right pane')]).toEqual([[], ['Untitled']])
  title().focus()
  press('1', title(), { code: 'Digit1' })
  expect(document.activeElement).toBe(document.body)
})

test("unsplit keeps the right pane's tabs", async () => {
  seed('a', { title: 'One' })
  seed('b', { title: 'Two' })
  seed('c', { title: 'Three' })
  render(() => <App />)
  const split = () => press('\\', window, { code: 'Backslash' })
  await openAll('One', 'Two')
  split()
  await openAll('Three')
  expect([tabs(), tabs('Right pane')]).toEqual([['One', 'Two'], ['Two', 'Three']])
  split()
  expect(screen.queryByRole('region', { name: 'Right pane' })).toBeNull()
  expect(tabs()).toEqual(['One', 'Two', 'Three'])
  expect(tab().textContent).toBe('Three×')

  // From the left pane, its own note stays, and so does its editor.
  split()
  await openAll('One')
  press('1', window, { code: 'Digit1' })
  const view = editor()
  split()
  expect(tabs()).toEqual(['One', 'Two', 'Three'])
  expect(tab().textContent).toBe('Three×')
  expect(editor()).toBe(view)
})

test("labels name this system's keys", async () => {
  render(() => <App />)
  await screen.findByText('No notes yet. Create a notebook or press Ctrl+N.')
  const check = () => {
    expect(document.body.textContent).not.toMatch(/[⌘⇧⌥]/)
    for (const el of document.querySelectorAll('[title], [aria-label]')) expect(`${el.getAttribute('title')} ${el.getAttribute('aria-label')}`).not.toMatch(/[⌘⇧⌥]/)
  }
  check()
  expect(screen.getByText('New note (Ctrl+N)')).toBeTruthy()
  expect(screen.getByText('or press Ctrl+K to open one')).toBeTruthy()
  expect(screen.getByLabelText('Search (Ctrl+K)')).toBeTruthy()
  expect(library().getByText('Ctrl+K')).toBeTruthy()
  expect(library().getByLabelText('New note, or from a template').title).toBe("New note, or from a template (Today's Note: Ctrl+Shift+D)")
  await newNote()
  expect(panel().getByText('Remind Me…').title).toBe('Remind Me… (Ctrl+Shift+R)')
  expect(panel().getByLabelText('Due date').title).toBe('Due Date… (Ctrl+Shift+Alt+D)')
  press('k')
  check()
  expect(within(openPalette()!).getByText('New note').closest('li')!.textContent).toBe('New noteCtrl+N')
})

test("the palette has every key's command", async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  const shown = () => {
    press('k')
    const rows = within(openPalette()!).getAllByRole('option').map((o) => o.textContent)
    press('k')
    return rows
  }
  const row = (s: (typeof SHORTCUTS)[number]) => s.label + keysOf(s.id!)
  const all = SHORTCUTS.filter((s) => s.id && s.id !== 'palette')
  const without = shown()
  expect(without).toEqual(expect.arrayContaining(all.filter((s) => !s.note).map(row)))
  for (const s of all.filter((s) => s.note)) expect(without).not.toContain(row(s))
  expect(without.filter((r) => r?.startsWith('Open the palette'))).toEqual([])
  await newNote()
  expect(shown().filter((r) => all.some((s) => row(s) === r))).toEqual(all.map(row))

  // Chosen there, they do what the key does.
  await palette('Source / preview')
  expect(document.activeElement).toBe(document.querySelector('article'))
  await palette('Remind Me…')
  await screen.findByRole('dialog', { name: 'Remind Me' })
})

const splitKey = () => press('\\', window, { code: 'Backslash' })
const inPane = (pane: string) => screen.getByRole('region', { name: pane })
const viewIn = (pane: string) => EditorView.findFromDOM(inPane(pane).querySelector<HTMLElement>('.cm-editor')!)!
/** The keyboard is in the editor of this pane, which shows this text. */
const typingIn = (pane: string, text: string) => waitFor(() => {
  expect(document.activeElement).toBe(inPane(pane).querySelector('.cm-content'))
  expect(viewIn(pane).state.doc.toString()).toBe(text)
})
const threeNotes = () => {
  localStorage.setItem('waymark.mode.p2', 'source')
  seed('a', { title: 'One' }, 'text one')
  seed('b', { title: 'Two' }, 'text two')
  seed('c', { title: 'Three' }, 'text three')
}

test("from Vim's prompt, our keys act after it has closed", async () => {
  await updateSettings({ editor: { vim: true } })
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('Two')
  press('1', window, { code: 'Digit1' })
  const prompt = () => inPane('Left pane').querySelector<HTMLInputElement>('.cm-vim-panel input')
  const openPrompt = () => {
    press(':', viewIn('Left pane').contentDOM, { code: 'Semicolon', shiftKey: true, ctrlKey: false })
    expect(document.activeElement).toBe(prompt())
  }
  openPrompt()
  expect(press('k', prompt()!)).toBe(false)
  await pause()
  expect(prompt()).toBeNull()
  expect(document.activeElement).toBe(screen.getByLabelText('Search notes and commands'))
  press('k')

  press('1', window, { code: 'Digit1' })
  openPrompt()
  press('2', prompt()!, { code: 'Digit2' })
  await pause()
  await typingIn('Right pane', 'text two')
  press('w')
  expect([tabs(), tabs('Right pane')]).toEqual([['One'], ['One']])
})

test('the keyboard goes with the tab', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two', 'Three')
  editor().focus()
  press('[', editor().contentDOM, { code: 'BracketLeft' })
  await typingIn('Left pane', 'text two')
  press(']', editor().contentDOM, { code: 'BracketRight' })
  await typingIn('Left pane', 'text three')
  press('w', editor().contentDOM)
  await typingIn('Left pane', 'text two')

  // The right pane's last tab: the keyboard goes to the left one, and the other way round.
  splitKey()
  await typingIn('Right pane', 'text two')
  press('w', viewIn('Right pane').contentDOM)
  expect(screen.queryByRole('region', { name: 'Right pane' })).toBeNull()
  await typingIn('Left pane', 'text two')
  splitKey()
  await typingIn('Right pane', 'text two')
  press('1', window, { code: 'Digit1' })
  press('w')
  await typingIn('Left pane', 'text one')
  press('w')
  expect(tabs()).toEqual([])
  await typingIn('Right pane', 'text two')
  press('w')
  expect(screen.queryByRole('tab')).toBeNull()
  expect(document.activeElement).toBe(document.body)
})

test('a note that loads late leaves the keyboard in the palette', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two')
  press('[', window, { code: 'BracketLeft' })
  press('k')
  await pause()
  expect(editor().state.doc.toString()).toBe('text one')
  expect(document.activeElement).toBe(screen.getByLabelText('Search notes and commands'))
})

test('the keyboard goes into a preview too, and a half-typed tag stays with its note', async () => {
  localStorage.setItem('waymark.mode.p1', 'preview')
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two')
  const field = panel().getByPlaceholderText('+ tag')
  field.focus()
  fireEvent.input(field, { target: { value: 'mine' } })
  press('[', field, { code: 'BracketLeft' })
  await waitFor(() => expect(document.activeElement).toBe(document.querySelector('article')))
  expect(document.querySelector('article')!.textContent).toContain('text one')
  await waitFor(() => expect(vault.notes.get('b')!.meta.tags).toEqual(['mine']))
  expect(vault.notes.get('a')!.meta.tags).toEqual([])
})

test("an unsplit from the left keeps that pane's cursor and undo", async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('Two')
  press('1', window, { code: 'Digit1' })
  const view = viewIn('Left pane')
  view.dispatch({ changes: { from: 0, insert: 'more ' }, selection: { anchor: 3 }, userEvent: 'input.type' })
  splitKey()
  await pause()
  expect(tabs()).toEqual(['One', 'Two'])
  expect(tab().textContent).toBe('One×')
  await typingIn('Left pane', 'more text one')
  expect(viewIn('Left pane').state.selection.main.head).toBe(3)
  press('z', viewIn('Left pane').contentDOM)
  expect(viewIn('Left pane').state.doc.toString()).toBe('text one')
})

test("an unsplit from the right puts the keyboard in that pane's note", async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await typingIn('Right pane', 'text one')
  splitKey() // the same note in both
  await typingIn('Left pane', 'text one')
  splitKey()
  await openAll('Two')
  viewIn('Right pane').focus()
  splitKey()
  await typingIn('Left pane', 'text two')
})

test('a held key acts once, except for going through the tabs', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two', 'Three')
  const held = (key: string, over: Partial<KeyboardEventInit> = {}) => {
    press(key, window, over)
    for (let i = 0; i < 3; i++) expect(press(key, window, { ...over, repeat: true })).toBe(false)
  }
  held('n')
  await pause()
  expect(calls('create_note')).toHaveLength(1)
  held('w')
  expect(tabs()).toEqual(['One', 'Two', 'Three'])
  held('e')
  expect(document.querySelector('article')).toBeTruthy()
  held('\\', { code: 'Backslash' })
  expect(screen.getByRole('region', { name: 'Right pane' })).toBeTruthy()
  splitKey()
  expect(tab().textContent).toBe('Three×')
  held('[', { code: 'BracketLeft' }) // four steps through three tabs
  expect(tab().textContent).toBe('Two×')
})

test('the palette has no Remind Me or Due Date for a template or a note in the Trash', async () => {
  seed('t1', { title: 'Log', template: true })
  seed('x', { title: 'Old', trashed: true })
  render(() => <App />)
  const shown = () => {
    press('k')
    const labels = within(openPalette()!).getAllByRole('option').map((o) => o.textContent!)
    press('k')
    return ['Remind Me…', 'Due Date…', 'Close tab'].filter((l) => labels.some((x) => x.startsWith(l)))
  }
  fireEvent.click(await library().findByRole('button', { name: /^Templates/ }))
  fireEvent.click(await library().findByText('Log', { selector: 'button.row span' }))
  await screen.findByRole('note')
  await pause()
  expect(shown()).toEqual(['Close tab'])
  fireEvent.click(screen.getByLabelText('Trash'))
  fireEvent.click(await library().findByText('Old'))
  await waitFor(() => expect(tabs()).toEqual(['Log', 'Old']))
  await pause()
  expect(shown()).toEqual(['Close tab'])
  await newNote()
  expect(shown()).toEqual(['Remind Me…', 'Due Date…', 'Close tab'])
})

const border = (name: string) => screen.getByRole('separator', { name })
/** Drags a border and lets go, unless told to hold on. */
const drag = (name: string, by: number, hold = false) => {
  const el = border(name)
  fireEvent.pointerDown(el, { pointerId: 1, clientX: 500, buttons: 1 })
  for (const clientX of [500 + by / 2, 500 + by]) fireEvent.pointerMove(el, { pointerId: 1, clientX, buttons: 1 })
  if (!hold) fireEvent.pointerUp(el, { pointerId: 1 })
}
const arrow = (name: string, key: string) => { fireEvent.keyDown(border(name), { key }); fireEvent.keyUp(border(name), { key }) }
const css = (name: string) => inPane('Left pane').parentElement!.style.getPropertyValue(name)
const savedLayouts = () => calls('settings_set').map((c) => c.args.patch.layout)
const resizeTo = (innerWidth: number) => { Object.assign(window, { innerWidth }); fireEvent(window, new Event('resize')) }
const toggleSidebar = (target?: Element) => press('b', target)
const toggleInfo = (target?: Element) => press('i', target, { altKey: true })
/** Which side panels are on screen. */
const panels = () => [screen.queryByRole('navigation', { name: 'Library' }) && 'Library', screen.queryByRole('complementary') && 'Note details'].filter(Boolean)

test("the sidebar's border", () => {
  render(() => <App />)
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['260px', '232px'])
  drag('Resize sidebar', 100, true)
  expect(css('--sidebar-w')).toBe('360px')
  expect(savedLayouts()).toEqual([])
  fireEvent.pointerUp(border('Resize sidebar'), { pointerId: 1 })
  expect(css('--sidebar-w')).toBe('360px')
  expect(savedLayouts()).toEqual([{ sidebarWidth: 360 }])
  arrow('Resize sidebar', 'ArrowLeft')
  expect(css('--sidebar-w')).toBe('344px')
  expect(border('Resize sidebar').getAttribute('aria-valuetext')).toBe('344 px')
  fireEvent.dblClick(border('Resize sidebar'))
  expect(css('--sidebar-w')).toBe('260px')
  expect(savedLayouts()).toEqual([{ sidebarWidth: 360 }, { sidebarWidth: 344 }, { sidebarWidth: 260 }])
})

test("the info panel's border", () => {
  render(() => <App />)
  drag('Resize info panel', -100)
  expect(css('--info-w')).toBe('332px')
  arrow('Resize info panel', 'ArrowRight')
  expect(css('--info-w')).toBe('316px')
  fireEvent.dblClick(border('Resize info panel'))
  expect(css('--info-w')).toBe('232px')
  expect(savedLayouts()).toEqual([{ infoWidth: 332 }, { infoWidth: 316 }, { infoWidth: 232 }])
})

test('the border between the panes', () => {
  render(() => <App />)
  const share = () => {
    const [left, right] = ['Left pane', 'Right pane'].map((p) => Number(inPane(p).style.flexGrow))
    expect(left + right).toBeCloseTo(1)
    return left
  }
  expect(inPane('Left pane').style.flexGrow).toBe('1')
  expect(screen.queryByRole('separator', { name: 'Resize panes' })).toBeNull()
  splitKey()
  expect(share()).toBe(0.5)
  drag('Resize panes', 101) // of 864 px
  const split = 533 / 864
  expect(share()).toBeCloseTo(split)
  expect(savedLayouts()).toEqual([{ split }])
  expect(border('Resize panes').getAttribute('aria-valuenow')).toBe('533')
  expect(border('Resize panes').getAttribute('aria-valuetext')).toBe('62 / 38')
  // Still a share after the sidebar's border moved, and a whole number to read out.
  drag('Resize sidebar', 51)
  expect(share()).toBeCloseTo(1 - 320 / 813)
  expect(border('Resize panes').getAttribute('aria-valuenow')).toBe('493')
  fireEvent.keyDown(border('Resize panes'), { key: 'Enter' })
  expect(share()).toBe(0.5)
  expect(border('Resize panes').getAttribute('aria-valuenow')).toBe('407')
  expect(savedLayouts()).toEqual([{ split }, { sidebarWidth: 311 }, { split: 0.5 }])
  resizeTo(600) // a tiling desktop may go under our least size
  expect(share()).toBe(0.5)
  expect(screen.queryByRole('separator')).toBeNull()
})

test('the border being dragged follows the pointer, and the other panel gives way', () => {
  Object.assign(window, { innerWidth: 1100 })
  render(() => <App />)
  splitKey()
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['236px', '180px'])
  drag('Resize info panel', -30, true)
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['206px', '210px'])
  fireEvent.pointerUp(border('Resize info panel'), { pointerId: 1 })
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['206px', '210px'])
  fireEvent.click(screen.getByLabelText('Tags')) // on screen already, so nothing moves
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['206px', '210px'])
  drag('Resize sidebar', 20)
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['226px', '190px'])
  // A reset shows its panel at that width again.
  fireEvent.dblClick(border('Resize info panel'))
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['184px', '232px'])
  fireEvent.dblClick(border('Resize sidebar'))
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['236px', '180px'])
  // What the small window did to the other one isn't saved.
  expect(savedLayouts()).toEqual([{ infoWidth: 210 }, { sidebarWidth: 226 }, { infoWidth: 232 }, { sidebarWidth: 260 }])
})

test('hiding keeps the width', async () => {
  render(() => <App />)
  drag('Resize sidebar', 100)
  drag('Resize info panel', -50)
  toggleSidebar()
  expect(panels()).toEqual(['Note details'])
  expect(screen.queryByRole('separator', { name: 'Resize sidebar' })).toBeNull()
  toggleInfo()
  expect(panels()).toEqual([])
  expect(vault.settings.value.layout).toMatchObject({ sidebarHidden: true, infoHidden: true })
  toggleSidebar()
  await palette('Show / hide info panel')
  expect(panels()).toEqual(['Library', 'Note details'])
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['360px', '282px'])
  expect(vault.settings.value.layout).toMatchObject({ sidebarWidth: 360, infoWidth: 282, sidebarHidden: false, infoHidden: false })
})

test('a panel hidden while its border is dragged keeps that width', () => {
  render(() => <App />)
  drag('Resize sidebar', 100, true)
  toggleSidebar()
  expect(panels()).toEqual(['Note details'])
  expect(vault.settings.value.layout).toMatchObject({ sidebarWidth: 360, sidebarHidden: true })
  toggleSidebar()
  expect(css('--sidebar-w')).toBe('360px')
  // Nothing of the drag is left over.
  fireEvent.dblClick(border('Resize sidebar'))
  expect(css('--sidebar-w')).toBe('260px')
})

test('a narrow window', () => {
  Object.assign(window, { innerWidth: 900 })
  render(() => <App />)
  expect(panels()).toEqual(['Library', 'Note details'])
  splitKey()
  expect(panels()).toEqual(['Library'])
  toggleInfo()
  expect(panels()).toEqual(['Note details'])
  toggleSidebar()
  expect(panels()).toEqual(['Library'])
  toggleInfo()
  // The rail asks for the sidebar too.
  fireEvent.click(screen.getByLabelText('Tags'))
  expect(panels()).toEqual(['Library'])
  resizeTo(1400)
  expect(panels()).toEqual(['Library', 'Note details'])
  expect([css('--sidebar-w'), css('--info-w')]).toEqual(['260px', '232px'])
  expect(savedLayouts()).toEqual([])

  toggleInfo()
  resizeTo(900)
  splitKey()
  resizeTo(1400)
  expect(panels()).toEqual(['Library']) // hidden by hand
})

test('what needs a hidden panel shows it', async () => {
  seed('a', { title: 'One' })
  render(() => <App />)
  await openAll('One')
  toggleSidebar()
  toggleInfo()
  expect(panels()).toEqual([])
  fireEvent.click(screen.getByLabelText('Tags'))
  expect(panels()).toEqual(['Library'])
  expect(screen.getByLabelText('Tags').getAttribute('aria-pressed')).toBe('true')
  press('D', window, { shiftKey: true, altKey: true })
  expect(panels()).toEqual(['Library', 'Note details'])
  expect(document.activeElement).toBe(panel().getByLabelText('Due date'))
  toggleSidebar()
  await palette('Show Trash')
  expect(panels()).toEqual(['Library', 'Note details'])
  // One that is on screen stays as it is, and nothing is written.
  const before = savedLayouts().length
  fireEvent.click(screen.getByLabelText('Notes'))
  press('D', window, { shiftKey: true, altKey: true })
  expect(savedLayouts()).toHaveLength(before)

  press('w')
  toggleInfo()
  press('D', window, { shiftKey: true, altKey: true }) // no note that could have one
  expect(panels()).toEqual(['Library'])
})

test('a note that opens leaves a hidden sidebar hidden', async () => {
  seed('a', { title: 'One' })
  render(() => <App />)
  await screen.findByText(/New note \(/)
  toggleSidebar()
  press('n')
  await waitFor(() => expect(tabs()).toHaveLength(1))
  today()
  await waitFor(() => expect(tabs()).toHaveLength(2))
  await emit('waymark://open-note', 'a')
  await waitFor(() => expect(tabs()).toHaveLength(3))
  expect(panels()).toEqual(['Note details'])
})

test('hiding a panel that has the focus gives it to the editor', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  const text = () => inPane(screen.queryByRole('region', { name: 'Right pane' }) ? 'Right pane' : 'Left pane').querySelector('.cm-content')
  const inLibrary = () => { const b = library().getByLabelText('New notebook'); b.focus(); return b }
  // The other panel's key leaves it alone.
  const button = inLibrary()
  toggleInfo(button)
  expect(document.activeElement).toBe(button)
  toggleSidebar(button)
  expect(document.activeElement).toBe(text())
  toggleSidebar()
  toggleInfo()
  expect(document.activeElement).toBe(text())

  // What is half typed there is kept.
  const field = () => panel().getByPlaceholderText('+ tag')
  field().focus()
  fireEvent.input(field(), { target: { value: 'mine' } })
  toggleInfo(field())
  expect(document.activeElement).toBe(text())
  await waitFor(() => expect(vault.notes.get('a')!.meta.tags).toEqual(['mine']))
  toggleInfo()

  // A panel that goes for want of room, by the other one's key and by the window.
  splitKey()
  await typingIn('Right pane', 'text one')
  inLibrary()
  resizeTo(900)
  expect(panels()).toEqual(['Note details']) // the one asked for last
  expect(document.activeElement).toBe(text())
  panel().getByLabelText('Status').focus()
  toggleSidebar(panel().getByLabelText('Status'))
  expect(panels()).toEqual(['Library'])
  expect(document.activeElement).toBe(text())
  // A note still loading takes it when it is there, not before: a letter would be an edit to an empty text.
  splitKey()
  splitKey()
  toggleInfo()
  expect(document.activeElement).toBe(document.body)
  await typingIn('Right pane', 'text one')
  toggleSidebar()
  // And with a handle that had it.
  border('Resize sidebar').focus()
  toggleSidebar(border('Resize sidebar'))
  expect(document.activeElement).toBe(text())
})

test('a window made narrow behind a dialog leaves the note without the keyboard', async () => {
  seed('a', { title: 'One' })
  render(() => <App />)
  await openAll('One')
  splitKey()
  await pause()
  fireEvent.click(screen.getByLabelText('Sync settings'))
  await screen.findByRole('dialog', { name: 'Settings' })
  ;(document.activeElement as HTMLElement).blur()
  resizeTo(900)
  expect(panels()).toEqual(['Library'])
  expect(document.activeElement).toBe(document.body)
})

test('a window made narrow behind the palette leaves the note without the keyboard', async () => {
  seed('a', { title: 'One' })
  render(() => <App />)
  await openAll('One')
  splitKey()
  await pause()
  press('k')
  screen.getByLabelText('Search notes and commands').blur()
  resizeTo(900)
  expect(panels()).toEqual(['Library'])
  expect(document.activeElement).toBe(document.body)
})

test('hiding, showing and resizing leave the editors as they are', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('Two')
  viewIn('Right pane').focus()
  const views = () => [viewIn('Left pane'), viewIn('Right pane')]
  const before = views()
  before[1].dispatch({ changes: { from: 0, insert: 'more ' }, selection: { anchor: 3 }, userEvent: 'input.type' })
  toggleSidebar(before[1].contentDOM)
  toggleInfo(before[1].contentDOM)
  drag('Resize panes', 80)
  resizeTo(900)
  toggleInfo(before[1].contentDOM)
  toggleSidebar(before[1].contentDOM)
  resizeTo(1400)
  views().forEach((v, i) => expect(v).toBe(before[i]))
  expect(document.activeElement).toBe(before[1].contentDOM)
  expect(before[1].state.selection.main.head).toBe(3)
  expect(before[1].state.doc.toString()).toBe('more text two')
  press('z', before[1].contentDOM)
  expect(before[1].state.doc.toString()).toBe('text two')
})

test('with Vim on, Ctrl+B in the editor is page up', async () => {
  await updateSettings({ editor: { vim: true } })
  render(() => <App />)
  const view = await newNote()
  toggleSidebar(view.contentDOM)
  expect(panels()).toEqual(['Library', 'Note details'])
  toggleSidebar(title())
  expect(panels()).toEqual(['Note details'])
  toggleInfo(view.contentDOM)
  expect(panels()).toEqual([])
})

test('a half-typed tag stays with its note when a new one opens', async () => {
  seed('a', { title: 'One' })
  seed('b', { title: 'Two' })
  render(() => <App />)
  const type = async (note: string, tag: string) => {
    await pause() // the list is drawn again after each change
    await openAll(note)
    const field = panel().getByPlaceholderText('+ tag')
    field.focus()
    fireEvent.input(field, { target: { value: tag } })
    return field
  }
  press('n', await type('One', 'first'))
  await waitFor(() => expect(vault.notes.get('a')!.meta.tags).toEqual(['first']))
  today({}, await type('Two', 'second'))
  await waitFor(() => expect(vault.notes.get('b')!.meta.tags).toEqual(['second']))
  await emit('waymark://open-note', (await type('One', 'third')) && 'b')
  await waitFor(() => expect(vault.notes.get('a')!.meta.tags).toEqual(['first', 'third']))
  expect([...vault.notes.values()].filter((n) => n.meta.tags.length)).toHaveLength(2)

  // Today's note again, from inside it: the caret stays.
  today()
  await pause()
  editor().focus()
  today({}, editor().contentDOM)
  await pause()
  expect(document.activeElement).toBe(editor().contentDOM)
})

test("Split / unsplit from the palette leaves the keyboard in the left pane's note", async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('Two')
  press('1', window, { code: 'Digit1' })
  await palette('Split / unsplit')
  await typingIn('Left pane', 'text one')
  // With the key, a caret elsewhere in that pane stays where it is.
  splitKey()
  await typingIn('Right pane', 'text one')
  press('1', window, { code: 'Digit1' })
  inPane('Left pane').querySelector<HTMLInputElement>('input')!.focus()
  splitKey()
  expect(document.activeElement).toBe(title())
})

/** The same, typed into Vim's prompt. */
const typed = (view: EditorView, command: string) => {
  press(':', view.contentDOM, { code: 'Semicolon', shiftKey: true, ctrlKey: false })
  const prompt = document.querySelector<HTMLInputElement>('.cm-vim-panel input')!
  prompt.value = command
  fireEvent.keyDown(prompt, { key: 'Enter', keyCode: 13 })
}
/** A command of Vim's `:` line, run in this editor. */
const ex = (view: EditorView, command: string) => Vim.handleEx(getCM(view) as never, command)
const vimNotes = async (...names: string[]) => {
  await updateSettings({ editor: { vim: true } })
  threeNotes()
  render(() => <App />)
  await openAll(...names)
}

test(':w saves before any timer runs', async () => {
  await vimNotes('One')
  editor().dispatch({ changes: { from: 0, insert: 'typed ' } })
  ex(editor(), 'w')
  for (let i = 0; i < 20; i++) await null // no timer runs between these
  expect(vault.notes.get('a')!.body).toBe('typed text one')
  expect(tabs()).toEqual(['One'])
})

test(':q closes the tab of its own pane', async () => {
  await vimNotes('One', 'Two')
  splitKey()
  await openAll('Three')
  press('1', window, { code: 'Digit1' })
  ex(viewIn('Right pane'), 'q')
  await pause()
  expect([tabs(), tabs('Right pane')]).toEqual([['One', 'Two'], ['Two']])
  await typingIn('Right pane', 'text two')
})

test("`:q` typed into Vim's prompt, with nothing thrown", async () => {
  const thrown: unknown[] = []
  const onError = (e: ErrorEvent) => thrown.push(e.error)
  window.addEventListener('error', onError)
  await vimNotes('One', 'Two')
  press(':', editor().contentDOM, { code: 'Semicolon', shiftKey: true, ctrlKey: false })
  const prompt = document.querySelector<HTMLInputElement>('.cm-vim-panel input')!
  prompt.value = 'q'
  fireEvent.keyDown(prompt, { key: 'Enter', keyCode: 13 })
  await typingIn('Left pane', 'text one')
  expect(tabs()).toEqual(['One'])
  expect(thrown).toEqual([])
  window.removeEventListener('error', onError)
})

test(':wq and :x save, then close', async () => {
  await vimNotes('One', 'Two', 'Three')
  editor().focus()
  for (const [command, id] of [['wq', 'c'], ['x', 'b']]) {
    const text = vault.notes.get(id)!.body
    await typingIn('Left pane', text)
    editor().dispatch({ changes: { from: 0, insert: 'more ' } })
    ex(editor(), command)
    await pause()
    expect(vault.notes.get(id)!.body).toBe(`more ${text}`)
  }
  expect(tabs()).toEqual(['One'])
})

test(':wq keeps the tab when the save fails', async () => {
  await vimNotes('One')
  vault.notes.delete('a') // the Vault now rejects every save of this note
  editor().dispatch({ changes: { from: 0, insert: 'lost?' } })
  ex(editor(), 'wq')
  expect((await screen.findByRole('alert')).textContent).toContain("Couldn't save")
  await pause()
  expect(tabs()).toHaveLength(1)
})

test(':e Beta opens it; :e Nope says so', async () => {
  seed('beta', { title: 'Beta' }, 'text beta')
  await vimNotes('One')
  const status = () => screen.getByRole('status').textContent
  ex(editor(), 'e Nope')
  await waitFor(() => expect(status()).toBe('No note called “Nope”'))
  ex(editor(), 'e') // nothing to open
  await pause()
  expect([status(), tabs()]).toEqual(['No note called “Nope”', ['One']])
  press(':', editor().contentDOM, { code: 'Semicolon', shiftKey: true, ctrlKey: false })
  const prompt = document.querySelector<HTMLInputElement>('.cm-vim-panel input')!
  prompt.value = 'e Beta'
  fireEvent.keyDown(prompt, { key: 'Enter', keyCode: 13 })
  await typingIn('Left pane', 'text beta')
  expect([status(), tabs()]).toEqual(['', ['One', 'Beta']])
})

test(':sp and :vs open the split, and leave one that is open', async () => {
  await vimNotes('One')
  for (const command of ['sp', 'vs']) {
    typed(viewIn('Left pane'), command)
    await typingIn('Right pane', 'text one')
    ex(viewIn('Left pane'), command)
    await pause()
    expect([tabs(), tabs('Right pane')]).toEqual([['One'], ['One']])
    press('\\', window, { code: 'Backslash' })
    await pause()
    expect(screen.queryByRole('region', { name: 'Right pane' })).toBeNull()
  }
})

const said = () => screen.getByRole('status').textContent

test(':e takes the whole title, and nothing from the Trash', async () => {
  seed('beta', { title: 'Beta' })
  seed('gone', { title: 'Plan', trashed: true })
  seed('holidays', { title: 'Planning holidays' })
  await vimNotes('One')
  for (const title of ['Bet', 'Plan']) {
    ex(editor(), `e ${title}`)
    await waitFor(() => expect(said()).toBe(`No note called “${title}”`))
    expect(screen.getByRole('status').title).toBe(said())
    expect(tabs()).toEqual(['One'])
  }
})

test.each<[string, string, Partial<NoteMeta>[]]>([
  ['a template', 'Meeting', [{ title: 'Meeting 12 Dec' }, { title: 'Meeting', template: true }]],
  ['a title stored decomposed', 'tiếng việt', [{ title: 'Tiếng Việt khác' }, { title: ' Tiếng Việt '.normalize('NFD') }]],
  ['a title without words', '🎉', [{ title: 'Party' }, { title: '🎉' }]],
  ['the last changed of two', 'Twin', [{ title: 'Twin', updatedAt: 1 }, { title: 'Twin', updatedAt: 9 }]],
  ['the pinned one of two', 'Twin', [{ title: 'Twin', updatedAt: 9 }, { title: 'Twin', pinned: true }]],
])(':e opens %s', async (_, title, notes) => {
  notes.forEach((meta, i) => seed(`n${i}`, meta, `text ${i}`)) // the last one is wanted
  await vimNotes('One')
  ex(editor(), `e ${title}`)
  await typingIn('Left pane', `text ${notes.length - 1}`)
  expect(said()).toBe('')
})

/** Holds the next save until the returned function is called. */
const slowSave = () => {
  const send = api.applyEdit
  let release!: () => void
  const held = new Promise<void>((r) => { release = r })
  vi.spyOn(api, 'applyEdit').mockImplementationOnce(async (...a) => { await held; return send(...a) })
  return release
}

test('a slow :wq leaves the keyboard in a dialog opened meanwhile', async () => {
  await vimNotes('One', 'Two')
  const release = slowSave()
  editor().focus()
  editor().dispatch({ changes: { from: 0, insert: 'more ' } })
  ex(editor(), 'wq')
  await pause()
  fireEvent.click(screen.getByLabelText('Sync settings'))
  const field = (await screen.findByRole('dialog', { name: 'Settings' })).querySelector<HTMLElement>('input, button')!
  field.focus()
  release()
  await waitFor(() => expect(tabs()).toEqual(['One']))
  await pause()
  expect(document.activeElement).toBe(field)
})

test('a slow :wq leaves the keyboard in the pane clicked meanwhile', async () => {
  await vimNotes('One', 'Two')
  splitKey()
  await openAll('Three')
  press('1', window, { code: 'Digit1' })
  const release = slowSave()
  viewIn('Left pane').dispatch({ changes: { from: 0, insert: 'more ' } })
  ex(viewIn('Left pane'), 'wq')
  await pause()
  fireEvent.mouseDown(inPane('Right pane'))
  viewIn('Right pane').focus()
  release()
  await waitFor(() => expect(tabs()).toEqual(['One']))
  await pause()
  await typingIn('Right pane', 'text three')
  press('w') // the app's focus stayed on the right too
  expect([tabs(), tabs('Right pane')]).toEqual([['One'], ['Two']])
})

test('hiding a panel in a narrow window brings no other one in', () => {
  Object.assign(window, { innerWidth: 900 })
  render(() => <App />)
  splitKey()
  toggleSidebar()
  expect(panels()).toEqual([])
  toggleSidebar()
  expect(panels()).toEqual(['Library'])
  toggleSidebar()
  toggleInfo() // asked for
  expect(panels()).toEqual(['Note details'])
  expect(savedLayouts()).toEqual([{ sidebarHidden: true }, { sidebarHidden: false }, { sidebarHidden: true }])

  // The other way round, until the window gets another width.
  toggleSidebar()
  toggleInfo()
  toggleInfo()
  expect(panels()).toEqual([])
  resizeTo(900) // only taller
  expect(panels()).toEqual([])
  resizeTo(910)
  expect(panels()).toEqual(['Library'])
  // Or until there is one pane.
  toggleInfo()
  toggleInfo()
  expect(panels()).toEqual([])
  splitKey()
  expect(panels()).toEqual(['Library'])
  expect(vault.settings.value.layout).toMatchObject({ sidebarHidden: false, infoHidden: true })
})

test('Ctrl+N gives the new note the keyboard', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().focus()
  press('n', editor().contentDOM)
  await typingIn('Left pane', '')
  await openAll('Two')
  const button = library().getByLabelText('New notebook')
  button.focus()
  press('n', button)
  await typingIn('Left pane', '')

  // Not when the person has gone on meanwhile.
  await openAll('One')
  editor().focus()
  press('n', editor().contentDOM)
  press('k')
  await pause()
  expect(tab().textContent).toBe('Untitled×')
  expect(document.activeElement).toBe(screen.getByLabelText('Search notes and commands'))
  press('k')
  press('n')
  fireEvent.click(screen.getByLabelText('Sync settings'))
  await screen.findByRole('dialog', { name: 'Settings' })
  await pause()
  expect(calls('create_note')).toHaveLength(4)
  expect(inDialog()).toBe(true)
  esc()
  await typingIn('Left pane', '')

  // Also when a button had it: the new note is what the person asked for last.
  const other = library().getByLabelText('New notebook')
  other.focus()
  press('n', other)
  pressKeys('Mod-,', other)
  await waitFor(() => expect(calls('create_note')).toHaveLength(5))
  await pause()
  expect(inDialog()).toBe(true)
  esc()
  await typingIn('Left pane', '')
})

test('a note from a notification gets the keyboard only if nothing else has it', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().focus()
  await emit('waymark://open-note', 'b')
  await typingIn('Left pane', 'text two') // its old place is gone
  // The note that is open already.
  ;(document.activeElement as HTMLElement).blur()
  await emit('waymark://open-note', 'b')
  await typingIn('Left pane', 'text two')
  const button = library().getByLabelText('New notebook')
  button.focus()
  await emit('waymark://open-note', 'c')
  await pause()
  expect(tab().textContent).toBe('Three×')
  expect(document.activeElement).toBe(button)
  button.blur()
  fireEvent.click(screen.getByLabelText('Sync settings'))
  await screen.findByRole('dialog', { name: 'Settings' })
  await emit('waymark://open-note', 'a')
  await pause()
  expect(tab().textContent).toBe('One×')
  expect(inDialog()).toBe(true)
  esc()
  await typingIn('Left pane', 'text one')
})

test('a half-typed tag stays with its note when the other pane is pressed', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  splitKey()
  await openAll('Two')
  const field = panel().getByPlaceholderText('+ tag')
  field.focus()
  fireEvent.input(field, { target: { value: 'mine' } })
  const other = inPane('Left pane').querySelector<HTMLInputElement>('input')!
  fireEvent.mouseDown(other) // the browser moves the focus after this
  other.focus()
  await waitFor(() => expect(calls('update_meta').map((c) => [c.args.id, c.args.patch.tags])).toEqual([['b', ['mine']]]))
})

test('a half-typed notebook name is kept when the sidebar goes, and an empty one is not', async () => {
  render(() => <App />)
  const type = async (value: string) => {
    fireEvent.click(await library().findByLabelText('New notebook'))
    const input = await screen.findByLabelText('Notebook name')
    await waitFor(() => expect(document.activeElement).toBe(input))
    fireEvent.input(input, { target: { value } })
    toggleSidebar(input)
    expect(panels()).toEqual(['Note details'])
    toggleSidebar()
  }
  await type('Pro')
  await library().findByText('Pro')
  await type(' ')
  await pause()
  expect(calls('create_notebook').map((c) => c.args.name)).toEqual(['Pro'])
})

test('the rail marks no list while the sidebar is hidden', () => {
  render(() => <App />)
  const pressed = () => ['Notes', 'Statuses', 'Reminders', 'Tags', 'Trash'].filter((l) => screen.getByLabelText(l).getAttribute('aria-pressed') === 'true')
  for (const list of ['Notes', 'Statuses', 'Reminders', 'Tags', 'Trash']) {
    fireEvent.click(screen.getByLabelText(list))
    expect(pressed()).toEqual([list])
    toggleSidebar()
    expect(pressed()).toEqual([])
  }
})

test('Ctrl+N in a pane that shows the preview is ready to type in', async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  splitKey()
  const right = () => inPane('Right pane').querySelector('article')
  await waitFor(() => expect(document.activeElement).toBe(right()))
  // Gone on to the palette meanwhile: the note only shows, as that pane shows notes.
  press('n', right()!)
  press('k')
  await pause()
  expect(tabs('Right pane')).toEqual(['One', 'Untitled'])
  expect(right()).toBeTruthy()
  expect(document.activeElement).toBe(screen.getByLabelText('Search notes and commands'))
  press('k')

  press('n')
  await waitFor(() => expect(tabs('Right pane')).toHaveLength(3))
  await typingIn('Right pane', '')
  expect(right()).toBeNull()
})

test("today's note that exists already gets the keyboard, if nothing else has it", async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  today()
  await typingIn('Left pane', '')
  await openAll('One')
  editor().focus()
  today({}, editor().contentDOM)
  await typingIn('Left pane', '')
  expect(calls('daily_note')).toHaveLength(2)
  expect(tabs()).toHaveLength(2)

  await openAll('One')
  const button = library().getByLabelText('New notebook')
  button.focus()
  today({}, button)
  await waitFor(() => expect(tab().textContent).not.toBe('One×'))
  await pause()
  expect(document.activeElement).toBe(button)
})

test('a note from a template leaves the keyboard in a palette opened meanwhile', async () => {
  seed('t1', { title: 'Log', template: true }, 'one')
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  await palette('New Note from Template: Log')
  press('k')
  await waitFor(() => expect(editor().state.doc.toString()).toBe('one'))
  await pause()
  expect(document.activeElement).toBe(screen.getByLabelText('Search notes and commands'))
})

/** The keyboard is in the open dialog. */
const inDialog = () => !!document.activeElement?.closest('[role="dialog"]')
const section = async () => within(await screen.findByRole('dialog', { name: 'Settings' })).getByRole('heading', { level: 2 }).textContent
/** As a person does it: the press comes first, and takes the keyboard unless it is told not to. */
const click = (el: HTMLElement) => { if (fireEvent.mouseDown(el)) el.focus(); fireEvent.click(el) }

test.each<[string, string, () => unknown]>([
  ['Ctrl+,', 'General', () => pressKeys('Mod-,')],
  ["the rail's Settings", 'General', () => click(screen.getByLabelText('Settings'))],
  ["the rail's Privacy", 'General', () => click(screen.getByLabelText('Privacy'))],
  ["the rail's Sync settings", 'Sync', () => click(screen.getByLabelText('Sync settings'))],
  ['the status bar', 'Sync', () => click(screen.getByText('Local only'))],
  ['Lock Note with no password set', 'General', () => click(panel().getByText('Lock Note'))],
  ["the palette's Settings", 'General', () => palette('Settings')],
  ["the palette's Privacy", 'General', () => palette('Privacy')],
  ["the palette's Sync settings", 'Sync', () => palette('Sync settings')],
  ["the palette's Export to Markdown…", 'Export', () => palette('Export to Markdown…')],
  ["the palette's Import Notes…", 'Import', () => palette('Import Notes…')],
])('every way into Settings: %s', async (_, name, open) => {
  render(() => <App />)
  await newNote()
  await screen.findByText('Local only')
  await open()
  expect(await section()).toBe(name)
  expect(dialogs()).toEqual(['Settings'])
  await pause() // what the section asks for has come
})

test('Open on an issue of an import closes Settings and opens the note', async () => {
  vault.sync.pickedFolder = '/notes'
  const make = vault.imports.one
  vault.imports.one = (i) => {
    const made = make(i) as { noteId: string }
    return { ...made, issues: i === 1 ? [{ noteTitle: 'Imported 1', message: 'Image not found: a.png', noteId: made.noteId }] : [] }
  }
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  await screen.findByText('Local only')
  fireEvent.click(screen.getByLabelText('Tags')) // away from the list of notes
  await palette('Import Notes…')
  fireEvent.click(await screen.findByRole('radio', { name: 'Markdown files' }))
  fireEvent.click(screen.getByText('Choose Folder…'))
  const start = await screen.findByText<HTMLButtonElement>('Import 3 Notes')
  await waitFor(() => expect(start.disabled).toBe(false))
  fireEvent.click(start)
  fireEvent.click(await screen.findByLabelText('Open Imported 1'))
  expect(dialogs()).toEqual([])
  await waitFor(() => expect(screen.getByRole('tab', { selected: true }).textContent).toContain('Imported 1'))
  await waitFor(() => expect(document.activeElement).toBe(editor().contentDOM))
  // The list has them all.
  for (const n of [0, 1, 2]) expect(await library().findByText(`Imported ${n}`)).toBeTruthy()
})

test.each([['Mod-,', 'Settings'], ['Mod-/', 'Keyboard shortcuts']])('%s from the palette closes it', async (keys, name) => {
  render(() => <App />)
  await newNote()
  press('k')
  expect(dialogs()).toEqual(['Command palette'])
  expect(pressKeys(keys, screen.getByLabelText('Search notes and commands'))).toBe(false)
  expect(dialogs()).toEqual([name])
  expect(inDialog()).toBe(true)
  await pause()
})

test('typing stays out of the note behind a dialog', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().focus()
  editor().dispatch({ selection: { anchor: 3 } })
  const behind = () => [inPane('Left pane').parentElement!.inert, document.querySelector('footer')!.inert]
  expect(behind()).toEqual([false, false])
  for (const keys of ['Mod-,', 'Mod-/', 'Mod-Shift-r']) {
    pressKeys(keys, editor().contentDOM)
    expect(inDialog(), keys).toBe(true)
    expect(behind(), keys).toEqual([true, true])
    esc()
    expect(dialogs(), keys).toEqual([])
    expect(behind(), keys).toEqual([false, false])
    expect(document.activeElement, keys).toBe(editor().contentDOM)
    expect(editor().state.selection.main.head).toBe(3)
  }
  await pause() // Settings had the lists read again

  const button = panel().getByRole('button', { name: 'Version History…' })
  click(button)
  await screen.findByRole('dialog', { name: 'Version History' })
  expect([inDialog(), ...behind()]).toEqual([true, true, true])
  esc()
  expect(behind()).toEqual([false, false])
  expect(document.activeElement).toBe(button)
  // From the palette too: the place is the one from before it.
  await palette('Version History…')
  await screen.findByRole('dialog', { name: 'Version History' })
  esc()
  expect(document.activeElement).toBe(button)
})

test('after a dialog the keyboard goes back to where it was', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  // A click that only opens the dialog doesn't count as a place, wherever the button is.
  for (const opener of [screen.getByLabelText('Settings'), screen.getByLabelText('Privacy'), screen.getByLabelText('Sync settings'), await screen.findByText('Local only')]) {
    editor().focus()
    click(opener)
    expect(inDialog()).toBe(true)
    esc()
    expect(document.activeElement).toBe(editor().contentDOM)
  }
  title().focus()
  pressKeys('Mod-,', title())
  esc()
  expect(document.activeElement).toBe(title())
  // From the keyboard the button is that place.
  const rail = screen.getByLabelText('Settings')
  rail.focus()
  fireEvent.click(rail)
  esc()
  expect(document.activeElement).toBe(rail)
  // A row of the list is drawn again with what closing Settings reads.
  await pause()
  const row = library().getByText('Two', { selector: 'button.row span' }).closest('button')!
  row.focus()
  pressKeys('Mod-,', row)
  esc()
  await waitFor(() => expect(row.isConnected).toBe(false))
  await typingIn('Left pane', 'text one')

  // The place is gone: the window got narrow, and the sidebar with it.
  splitKey()
  await typingIn('Right pane', 'text one')
  const button = library().getByLabelText('New notebook')
  button.focus()
  toggleInfo(button)
  toggleInfo(button) // asked for last, so the sidebar gives way
  pressKeys('Mod-,', button)
  resizeTo(900)
  expect(panels()).toEqual(['Note details'])
  expect(inDialog()).toBe(true)
  esc()
  await typingIn('Right pane', 'text one')
})

test('closing Settings refreshes what it can change', async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  await screen.findByText('Local only')
  const asked = calls('agents_see_personal').length
  pressKeys('Mod-,')
  await pause()
  vault.sync.status = { ...vault.sync.status, folder: '/shared/Waymark' }
  seed('b', { title: 'From the folder' })
  vault.away.push('a')
  expect(library().queryByText('From the folder')).toBeNull()
  esc()
  await library().findByText('From the folder')
  await screen.findByText(/^Synced · Waymark/)
  await screen.findByText('This note is locked')
  expect(calls('agents_see_personal').length).toBe(asked + 1)
})

test('the settings notice shows once, in Settings while that is open', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  pressKeys('Mod-,')
  const dialog = await screen.findByRole('dialog', { name: 'Settings' })
  vault.settings.refuse = true
  fireEvent.click(within(dialog).getByLabelText('Teal'))
  expect(dialog.contains(await screen.findByRole('alert'))).toBe(true)
  await pause()
  esc()
  expect(screen.getByRole('alert').textContent).toContain("Couldn't save your settings")
})

test("the web view's menu, which has Refresh, only comes where there is text to copy or paste", async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  pressKeys('Mod-,')
  const dialog = await screen.findByRole('dialog', { name: 'Settings' })
  await within(dialog).findByLabelText('Password')
  const comes = (el: Element) => fireEvent.contextMenu(el)
  // What is typed into, also inside the editor.
  expect(comes(within(dialog).getByLabelText('Password'))).toBe(true)
  expect(comes(title())).toBe(true)
  expect(comes(editor().contentDOM.querySelector('.cm-line')!)).toBe(true)
  // A tick box has the page's own menu.
  for (const el of [within(dialog).getByLabelText('Teal'), within(dialog).getByText('Accent colour'), dialog.parentElement!, library().getByText('One'), document.body]) expect(comes(el)).toBe(false)
  // Selected text has it, and nothing beside or around that text.
  getSelection()!.selectAllChildren(within(dialog).getByText('Accent colour'))
  expect(comes(within(dialog).getByText('Accent colour'))).toBe(true)
  for (const el of [within(dialog).getByLabelText('Teal'), within(dialog).getByText('A light theme is planned.'), within(dialog).getByRole('button', { name: 'Editor' }), dialog, dialog.parentElement!, document.body]) expect(comes(el)).toBe(false)
  getSelection()!.removeAllRanges()
})

test("a picture in the preview has the web view's menu, a link and a locked note's picture do not", async () => {
  localStorage.setItem('waymark.mode.p1', 'preview')
  const picture = `![](wm-img://${'a'.repeat(64)})`
  seed('a', { title: 'One' }, `${picture}\n\n[site](https://example.com)\n\n[${picture}](https://example.com)`)
  seed('b', { title: 'Two', locked: true }, picture)
  render(() => <App />)
  await openAll('One')
  const article = () => inPane('Left pane').querySelector('article')!
  await waitFor(() => expect(article().querySelectorAll('img')).toHaveLength(2))
  const [alone, linked] = article().querySelectorAll('img')
  expect(fireEvent.contextMenu(alone)).toBe(true)
  // Open Link would replace the app.
  expect(fireEvent.contextMenu(linked)).toBe(false)
  const link = within(article()).getByText('site')
  expect(fireEvent.contextMenu(link)).toBe(false)
  getSelection()!.selectAllChildren(link)
  expect(fireEvent.contextMenu(link)).toBe(false)
  getSelection()!.removeAllRanges()
  await openAll('Two')
  await waitFor(() => expect(article().querySelectorAll('img')).toHaveLength(1))
  expect(fireEvent.contextMenu(article().querySelector('img')!)).toBe(false)
})

test('a page that starts has no recovery key on it', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  expect(calls('recovery_key_shown').map((c) => c.args.on)).toEqual([false])
})

test('a recovery key that nobody said they saved is shown again when the app starts', async () => {
  vault.sync.unsavedKey = { key: 'WXYZ-2345', server: 'https://notes.example.com', user: 'alice' }
  render(() => <App />)
  const settings = within(await screen.findByRole('dialog', { name: 'Settings' }))
  expect(await settings.findByText('WXYZ-2345')).toBeTruthy()
  expect(settings.getByText('alice on https://notes.example.com')).toBeTruthy() // it may be another account than today's
  expect(document.activeElement).toBe(screen.getByRole('dialog')) // on no button: a Return typed for a note saves nothing
  expect(settings.getByRole('heading', { level: 2 }).textContent).toBe('Sync')
  expect(calls('recovery_key_shown').slice(-1)[0].args.on).toBe(true)
  esc()
  expect(dialogs()).toHaveLength(1)
  expect(calls('recovery_key_saved')).toEqual([])
  fireEvent.click(settings.getByText('I’ve saved it'))
  expect(calls('recovery_key_saved').map((c) => c.args)).toEqual([{ key: 'WXYZ-2345' }])
  expect(calls('recovery_key_shown').slice(-1)[0].args.on).toBe(false)
  esc()
  expect(dialogs()).toEqual([])
})

test('leaving the palette without a choice gives the keyboard back', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().dispatch({ selection: { anchor: 3 } })
  const search = () => screen.getByLabelText('Search notes and commands')
  for (const place of [editor().contentDOM, title(), library().getByLabelText('New notebook')]) {
    for (const leave of [esc, () => pressKeys('Mod-k', search()), () => click(screen.getByRole('dialog').parentElement!)]) {
      place.focus()
      pressKeys('Mod-k', place)
      expect(document.activeElement).toBe(search())
      leave()
      expect(dialogs()).toEqual([])
      expect(document.activeElement).toBe(place)
    }
  }
  expect(editor().state.selection.main.head).toBe(3)
  // A click that only opens it doesn't count as a place.
  for (const opener of [screen.getByLabelText(/^Search \(/), library().getByRole('button', { name: /^Search/ })]) {
    editor().focus()
    click(opener)
    expect(document.activeElement).toBe(search())
    esc()
    expect(document.activeElement).toBe(editor().contentDOM)
  }
  // With nobody's place to go back to, the open note has it.
  ;(document.activeElement as HTMLElement).blur()
  press('k')
  esc()
  await typingIn('Left pane', 'text one')
  // A choice goes where it goes.
  title().focus()
  await palette('Settings')
  expect(inDialog()).toBe(true)
  await pause()
})

test('Lock Note asks for Settings late: not over a dialog, and in place of the palette', async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  let answer!: () => void
  const status = vi.spyOn(api, 'lockStatus').mockImplementation(() => new Promise((r) => { answer = () => r({ set_up: false, unlocked: false, keys: [] }) }))
  const lockNote = async () => {
    status.mockClear()
    fireEvent.click(panel().getByText('Lock Note'))
    await waitFor(() => expect(status).toHaveBeenCalled())
  }
  await lockNote()
  pressKeys('Mod-/')
  answer()
  await pause()
  expect(dialogs()).toEqual(['Keyboard shortcuts'])
  esc()
  await lockNote()
  press('k')
  answer()
  await pause()
  expect(dialogs()).toEqual(['Settings'])
  status.mockRestore()
})

test("with Vim on, the palette leaves out the keys that are Vim's", async () => {
  render(() => <App />)
  await newNote()
  const row = async (label: string) => {
    const list = within(await screen.findByRole('dialog', { name: 'Command palette' }))
    return (await list.findByText(label)).closest('button')!.textContent
  }
  press('k')
  for (const [label, keys] of [['New note', 'Mod-n'], ['Close tab', 'Mod-w'], ['Source / preview', 'Mod-e'], ['Settings', 'Mod-,']]) expect(await row(label)).toBe(label + formatKeys(keys))
  await updateSettings({ editor: { vim: true } })
  for (const label of ['New note', 'Close tab', 'Source / preview', 'Previous tab', 'Show / hide sidebar']) expect(await row(label)).toBe(label)
  for (const [label, keys] of [['Settings', 'Mod-,'], ['Next tab', 'Mod-]']]) expect(await row(label)).toBe(label + formatKeys(keys))
})

test('a notification and Ctrl+] leave a preview a preview', async () => {
  localStorage.setItem('waymark.mode.p1', 'preview')
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two')
  const stays = (name: string) => waitFor(() => {
    expect(tab().textContent).toBe(`${name}×`)
    const article = inPane('Left pane').querySelector('article')
    expect(article).toBeTruthy()
    expect(document.activeElement).toBe(article)
  })
  await emit('waymark://open-note', 'c')
  await stays('Three')
  pressKeys('Mod-]')
  await stays('One')
  await pause()
  await stays('One')
})

/** What the browser sends to the text its page-wide undo list comes to next. */
const history = (inputType: string, target: Element) =>
  fireEvent(target, new InputEvent('beforeinput', { inputType, bubbles: true, cancelable: true }))

test.each<[string, () => unknown]>([
  ['Settings', () => pressKeys('Mod-,')],
  ['Keyboard shortcuts', () => pressKeys('Mod-/')],
  ['Remind Me', () => pressKeys('Mod-Shift-r')],
  ['Version History', () => palette('Version History…')],
  ['Command palette', () => pressKeys('Mod-k')],
])('undo and redo behind %s leave the note alone', async (name, open) => {
  seed('a', { title: 'One' }, 'text')
  render(() => <App />)
  await openAll('One')
  const text = () => editor().state.doc.toString()
  // One step to undo and one to redo.
  for (const insert of [' typed', ' more']) editor().dispatch({ changes: { from: text().length, insert }, annotations: isolateHistory.of('full') })
  history('historyUndo', editor().contentDOM)
  expect(text()).toBe('text typed')

  await open()
  const dialog = await screen.findByRole('dialog', { name })
  const had = document.activeElement as HTMLElement
  const field = dialog.appendChild(document.createElement('input'))
  for (const type of ['historyUndo', 'historyRedo']) {
    // The dialog's own fields keep theirs.
    field.focus()
    expect(history(type, field)).toBe(true)
    for (const target of [editor().contentDOM, title()]) expect(history(type, target)).toBe(false)
    // After a click beside its fields nobody has the keyboard.
    field.blur()
    nobody()
    for (const target of [editor().contentDOM, title()]) expect(history(type, target)).toBe(false)
    expect(text()).toBe('text typed')
  }
  had.focus()
  esc()
  expect(dialogs()).toEqual([])
  history('historyRedo', editor().contentDOM)
  expect(text()).toBe('text typed more')
})

test('undo in the title or the tag field does not go on in the text', async () => {
  seed('a', { title: 'One' }, 'text')
  render(() => <App />)
  await openAll('One')
  const text = () => editor().state.doc.toString()
  editor().dispatch({ changes: { from: 4, insert: ' typed' }, userEvent: 'input.type' })
  for (const field of [title(), panel().getByPlaceholderText('+ tag')]) {
    field.focus()
    expect(history('historyUndo', field)).toBe(true)
    expect(history('historyUndo', editor().contentDOM)).toBe(false)
    expect(text()).toBe('text typed')
  }
  // With the keyboard on nobody it is still the text's.
  ;(document.activeElement as HTMLElement).blur()
  history('historyUndo', editor().contentDOM)
  expect(text()).toBe('text')
})

test("undo in a locked note's password field leaves the note beside it alone", async () => {
  threeNotes()
  vault.away.push('b')
  render(() => <App />)
  await openAll('One')
  editor().dispatch({ changes: { from: 0, insert: 'typed ' }, userEvent: 'input.type' })
  splitKey()
  await openAll('Two')
  const field = await screen.findByLabelText('Password')
  field.focus()
  expect(history('historyUndo', field)).toBe(true)
  expect(history('historyUndo', editor().contentDOM)).toBe(false)
  expect(editor().state.doc.toString()).toBe('typed text one')
  editor().focus()
  history('historyUndo', editor().contentDOM)
  expect(editor().state.doc.toString()).toBe('text one')
})

/** Drags this over an element and drops it there: whether the web view does what it does with it by itself, for each step. */
const dropOn = (el: Element, types: string[], data: Record<string, string> = {}, files: File[] = []) => {
  const dataTransfer = { types, files, getData: (type: string) => data[type] ?? '' }
  return [fireEvent.dragOver(el, { dataTransfer }), fireEvent.drop(el, { dataTransfer })]
}
const dropFile = (el: Element, file = new File(['x'], 'x.pdf', { type: 'application/pdf' })) => dropOn(el, ['Files'], {}, [file])

test('a file or a link dropped on the window opens nothing in its place', async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  const inWindow = () => [title(), library().getByText('One'), panel().getByText('Version History…'), document.querySelector('footer')!, document.body]
  const refused = (el: Element) => {
    expect(dropFile(el)).toEqual([false, false])
    // Some file managers send only the file's address.
    if (el !== title()) expect(dropOn(el, ['text/uri-list', 'text/plain'])).toEqual([false, false])
  }
  inWindow().forEach(refused)
  for (const [keys, name] of [['Mod-,', 'Settings'], ['Mod-/', 'Keyboard shortcuts'], ['Mod-Shift-r', 'Remind Me'], ['Mod-k', 'Command palette']]) {
    pressKeys(keys)
    const dialog = screen.getByRole('dialog', { name })
    refused(dialog)
    refused(dialog.parentElement!) // the backdrop
    esc()
  }
  await pause()
})

test('what is dropped where it belongs still arrives', async () => {
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  await openAll('One')
  fireEvent.click(library().getByLabelText('New notebook'))
  await typeName('Work')
  // A picture into the text.
  dropFile(editor().contentDOM, Object.assign(new File(['x'], 'x.png', { type: 'image/png' }), { arrayBuffer: async () => new ArrayBuffer(1) }))
  await waitFor(() => expect(editor().state.doc.toString()).toContain(`![](wm-img://${'a'.repeat(64)})`))
  // A note on a notebook.
  dropOn(await library().findByText('Work'), ['waymark/note'], { 'waymark/note': 'a' })
  await waitFor(() => expect(calls('update_meta').map((c) => c.args)).toEqual([{ id: 'a', patch: { notebookId: expect.any(String) } }]))
  // Text, and a link's address, into a field: that is the web view's own doing.
  expect(dropOn(title(), ['text/plain'])).toEqual([true, true])
  expect(dropOn(title(), ['text/uri-list', 'text/plain'])).toEqual([true, true])
})

/** Holds the answers of this call back until `go()`, as a sync round that has the vault does. */
const slow = (name: 'createNote' | 'dailyNote' | 'newFromTemplate' | 'addImage') => {
  const real = api[name] as (...a: unknown[]) => Promise<unknown>
  const held: (() => void)[] = []
  vi.spyOn(api, name).mockImplementation((async (...a: unknown[]) => { await new Promise<void>((r) => held.push(r)); return real(...a) }) as never)
  return { asked: () => waitFor(() => expect(held.length).toBeGreaterThan(0)), go: () => held.splice(0).forEach((r) => r()) }
}
const nobody = () => expect(document.activeElement).toBe(document.body)

test.each<[string, Parameters<typeof slow>[0], () => unknown]>([
  ['Ctrl+N', 'createNote', () => press('n', document.activeElement!)],
  ["Today's Note", 'dailyNote', () => today({}, document.activeElement!)],
  ['a template', 'newFromTemplate', () => palette('New Note from Template: Log')],
  ['New note in the palette', 'createNote', () => palette('New note')],
])('until the note from %s is there, no note has the keyboard', async (_, call, make) => {
  threeNotes()
  seed('t1', { title: 'Log', template: true }, 'log')
  render(() => <App />)
  await openAll('One')
  const answer = slow(call)
  for (const from of [() => editor().contentDOM, title, () => panel().getByPlaceholderText('+ tag'), () => panel().getByLabelText('Status')]) {
    await openAll('One')
    from().focus()
    await make()
    nobody()
    await answer.asked()
    // Nothing else hands it to the old note meanwhile.
    toggleInfo()
    toggleInfo()
    press('k')
    esc()
    pressKeys('Mod-,')
    esc()
    await pause()
    nobody()
    answer.go()
    await waitFor(() => expect(tab().textContent).not.toBe('One×'))
    await waitFor(() => expect(inPane('Left pane').contains(document.activeElement)).toBe(true))
    expect(viewIn('Left pane').state.doc.toString()).not.toBe('text one')
  }
  expect(vault.notes.get('a')!.body).toBe('text one')
})

test('a note that is not made, or not wanted any more, gives the keyboard back', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().focus()
  const failing = vi.spyOn(api, 'createNote').mockRejectedValueOnce('the vault is busy')
  press('n', editor().contentDOM)
  nobody()
  await screen.findByText('the vault is busy')
  await typingIn('Left pane', 'text one')
  failing.mockRestore()

  const answer = slow('createNote')
  press('n', editor().contentDOM)
  await answer.asked()
  fireEvent.click(screen.getByLabelText('Tags'))
  nobody()
  answer.go()
  await typingIn('Left pane', 'text one')
  expect(tabs()).toEqual(['One'])
})

test('a second Ctrl+N makes no second note while the first is on its way', async () => {
  render(() => <App />)
  await screen.findByText(/No notes yet/)
  const answer = slow('createNote')
  press('n')
  press('n')
  answer.go()
  await typingIn('Left pane', '')
  expect(calls('create_note')).toHaveLength(1)
  press('n')
  answer.go()
  await waitFor(() => expect(tabs()).toHaveLength(2))
  expect(calls('create_note')).toHaveLength(2)
})

test('after a choice in the palette the note has the keyboard', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().dispatch({ selection: { anchor: 3 } })
  // A command leaves it where it was.
  for (const place of [editor().contentDOM, title()]) {
    for (const command of ['Toggle Vim', 'Toggle Vim', 'Save now', 'Lock Now', 'Show Statuses', 'Show Tags', 'Show Reminders', 'Show Trash', 'Previous tab', 'Show / hide info panel', 'Show / hide info panel']) {
      place.focus()
      await palette(command)
      expect(document.activeElement, command).toBe(place)
      await pause()
      expect(document.activeElement, command).toBe(place)
    }
    // Its key, pressed in the open palette, does the same.
    for (const keys of ['Mod-s', 'Mod-]']) {
      place.focus()
      press('k')
      pressKeys(keys, screen.getByLabelText('Search notes and commands'))
      expect(openPalette()).toBeNull()
      expect(document.activeElement, keys).toBe(place)
    }
  }
  expect(editor().state.selection.main.head).toBe(3)

  // A note opened there is what the person types in next, also the one that is open.
  fireEvent.click(screen.getByLabelText('Notes'))
  for (const [name, text] of [['Two', 'text two'], ['Two', 'text two'], ['One', 'text one']]) {
    title().focus()
    press('k')
    fireEvent.input(screen.getByLabelText('Search notes and commands'), { target: { value: name } })
    fireEvent.click(await within(openPalette()!).findByText(name))
    await typingIn('Left pane', text)
  }
  // Not the field of the panel beside it, which is about another note by then.
  panel().getByPlaceholderText('+ tag').focus()
  await palette('Next tab')
  await typingIn('Left pane', 'text two')
  // What has a field of its own keeps it, and a dialog gives it back to the place from before the palette.
  await palette('Due Date…')
  expect(document.activeElement).toBe(panel().getByLabelText('Due date'))
  title().focus()
  await palette('Remind Me…')
  expect(inDialog()).toBe(true)
  esc()
  expect(document.activeElement).toBe(title())
  await palette('Split / unsplit')
  await typingIn('Right pane', 'text two')
})

test("the status bar's Vim button leaves the keyboard in the text", async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  editor().focus()
  click(screen.getByRole('button', { name: 'Vim off' }))
  await screen.findByText(/^Vim · NORMAL/)
  expect(document.activeElement).toBe(editor().contentDOM)
})

const PICTURE = `![](wm-img://${'a'.repeat(64)})\n`
const image = () => Object.assign(new File(['x'], 'x.png', { type: 'image/png' }), { arrayBuffer: async () => new ArrayBuffer(1) })
const pasteImage = () => fireEvent(editor().contentDOM, Object.assign(new Event('paste', { bubbles: true, cancelable: true }), { clipboardData: { files: [image()], types: ['Files'], getData: () => '' } }))
const typeIn = (text: string) => editor().dispatch(editor().state.replaceSelection(text))

test('typing on while a picture is stored: it goes where it was put, and the caret stays with the typing', async () => {
  seed('a', { title: 'One' }, 'first\nlast')
  render(() => <App />)
  await openAll('One')
  const text = () => editor().state.doc.toString()
  const answer = slow('addImage')
  // Pasted over nothing and with nothing typed, the caret is after it.
  editor().dispatch({ selection: { anchor: 6 } })
  pasteImage()
  await answer.asked()
  typeIn('abc')
  // A change before it moves it along, and not into a word.
  editor().dispatch({ changes: { from: 0, insert: 'the ' } })
  answer.go()
  await waitFor(() => expect(text()).toBe(`the first\n${PICTURE}abclast`))
  typeIn('def')
  expect(text()).toBe(`the first\n${PICTURE}abcdeflast`)

  editor().dispatch({ selection: { anchor: 0, head: 3 } })
  pasteImage()
  await answer.asked()
  answer.go()
  await waitFor(() => expect(text()).toBe(`the${PICTURE} first\n${PICTURE}abcdeflast`))
  typeIn('X') // the words that were selected stay
  expect(text()).toBe(`the${PICTURE}X first\n${PICTURE}abcdeflast`)

  // Dropped, it goes to the place under the mouse, and the caret with it.
  editor().dispatch({ changes: { from: 0, to: text().length, insert: 'end' }, selection: { anchor: 0 } })
  vi.spyOn(editor(), 'posAtCoords').mockReturnValue(3)
  dropFile(editor().contentDOM, image())
  await answer.asked()
  answer.go()
  await waitFor(() => expect(text()).toBe(`end${PICTURE}`))
  expect(editor().state.selection.main.head).toBe(text().length)
})

test('a picture still being stored when its note is left goes to the end of that note', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  const answer = slow('addImage')
  editor().dispatch({ selection: { anchor: 0 } })
  pasteImage()
  await answer.asked()
  typeIn('typed ')
  await openAll('Two')
  answer.go()
  await waitFor(() => expect(vault.notes.get('a')!.body).toBe(`typed text one\n${PICTURE}`))
  expect(vault.notes.get('b')!.body).toBe('text two')
  expect(editor().state.doc.toString()).toBe('text two')
  expect(screen.queryByRole('alert')).toBeNull()

  // Back in it before the answer: it shows there too, beside what is being typed.
  pasteImage()
  await answer.asked()
  await openAll('One', 'Two')
  typeIn('more ')
  answer.go()
  await waitFor(() => expect(editor().state.doc.toString()).toBe(`more text two\n${PICTURE}`))
  await waitFor(() => expect(vault.notes.get('b')!.body).toBe(`more text two\n${PICTURE}`))
})

test('a picture for a note with Windows line ends that was left goes to its end', async () => {
  threeNotes()
  vault.notes.get('a')!.body = 'one\r\ntwo\r\nend'
  render(() => <App />)
  await openAll('One')
  const answer = slow('addImage')
  pasteImage()
  await answer.asked()
  editor().dispatch({ changes: { from: 7, insert: '!' } })
  await openAll('Two')
  answer.go()
  await waitFor(() => expect(vault.notes.get('a')!.body).toBe(`one\r\ntwo!\r\nend\n${PICTURE}`))
})

test.each([['shown', false], ['left', true]])('a picture for a note that was deleted for good meanwhile, %s, is reported without its id', async (_, left) => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  const answer = slow('addImage')
  pasteImage()
  await answer.asked()
  if (left) await openAll('Two')
  vault.notes.delete('a')
  await emit('waymark://synced')
  await waitFor(() => expect(tabs()).toEqual(left ? ['Two'] : []))
  answer.go()
  expect((await screen.findByRole('alert')).firstChild!.textContent).toBe("The picture wasn't added: the note was deleted for good.")
})

test.each(['deleted for good', 'put in the Trash'])('typing goes into no other note when the open one is %s elsewhere', async (how) => {
  threeNotes()
  render(() => <App />)
  for (const from of [() => editor().contentDOM, title, () => panel().getByPlaceholderText('+ tag')]) {
    seed('a', { title: 'One' }, 'text one')
    await emit('waymark://synced')
    await openAll('Two', 'One')
    from().focus()
    if (from() instanceof HTMLInputElement && from() !== title()) fireEvent.input(from(), { target: { value: 'mine' } })
    if (how === 'put in the Trash') vault.notes.get('a')!.meta = { ...vault.notes.get('a')!.meta, trashed: true }
    else vault.notes.delete('a')
    await emit('waymark://synced')
    await waitFor(() => expect(tabs()).toEqual(['Two']))
    await pause()
    nobody()
  }
  expect((panel().getByPlaceholderText('+ tag') as HTMLInputElement).value).toBe('')
  expect(vault.notes.get('b')).toMatchObject({ body: 'text two', meta: { title: 'Two', tags: [] } })
  if (how === 'put in the Trash') expect(vault.notes.get('a')!.meta.tags).toEqual(['mine'])
  expect(screen.queryByRole('alert')).toBeNull()
  // From then on, the keys that ask for it give the other note the keyboard.
  pressKeys('Mod-1')
  await typingIn('Left pane', 'text two')
})

test('going to the tab of a note that was just deleted for good elsewhere says nothing, and the tab closes', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One', 'Two')
  vault.notes.delete('a') // the lists don't know yet
  pressKeys('Mod-[')
  await pause()
  pressKeys('Mod-1') // tries again
  await pause()
  expect(screen.queryByRole('alert')).toBeNull()
  await emit('waymark://synced')
  await waitFor(() => expect(tabs()).toEqual(['Two']))
  await pause()
  expect(screen.queryByRole('alert')).toBeNull()
  nobody()
  expect(editor().state.doc.toString()).toBe('text two')
})

test('the reminder dialog of a note that is deleted for good elsewhere closes, and the keyboard goes to no other note', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('Two', 'One')
  pressKeys('Mod-Shift-r')
  within(await screen.findByRole('dialog', { name: 'Remind Me' })).getByLabelText('Message').focus()
  vault.notes.delete('a')
  await emit('waymark://synced')
  await waitFor(() => expect(tabs()).toEqual(['Two']))
  await pause()
  expect(dialogs()).toEqual([])
  nobody()
  expect(screen.queryByRole('alert')).toBeNull()
})

test('typing goes on into no other note when the reminder of a note in a tab behind goes with its note', async () => {
  threeNotes()
  const { listNotes } = api
  vi.spyOn(api, 'listNotes').mockImplementation(async (f) => (await listNotes(f)).map((n) =>
    n.meta.title === 'One' ? { ...n, reminder: { dueAt: null, dueKey: null, nextAt: 9e15, nextKey: 'k', missed: 0, bucket: 'upcoming' } } : n))
  render(() => <App />)
  await openAll('One', 'Two')
  fireEvent.click(screen.getByLabelText('Reminders'))
  fireEvent.click(await screen.findByLabelText('Edit reminder for One'))
  within(await screen.findByRole('dialog', { name: 'Remind Me' })).getByLabelText('Message').focus()
  vault.notes.delete('a')
  await emit('waymark://synced')
  await waitFor(() => expect(dialogs()).toEqual([]))
  nobody()
  await waitFor(() => expect(tabs()).toEqual(['Two']))
  await pause()
  nobody()
})

test('a picture that can no longer be put into its note is reported', async () => {
  threeNotes()
  render(() => <App />)
  await openAll('One')
  const answer = slow('addImage')
  pasteImage()
  await answer.asked()
  await openAll('Two')
  vault.away.push('a')
  answer.go()
  expect((await screen.findByRole('alert')).textContent).toContain("The picture wasn't added: the note is locked")
})

test.each(['source', 'preview'])('Ctrl+1 and Ctrl+2 load a note again that failed to load, in the %s', async (mode) => {
  localStorage.setItem('waymark.mode.p1', mode)
  localStorage.setItem('waymark.mode.p2', mode)
  seed('a', { title: 'One' }, 'text one')
  render(() => <App />)
  const failing = vi.spyOn(api, 'note').mockRejectedValueOnce('disk')
  await openAll('One')
  await screen.findByText('disk')
  const has = (pane: string) => waitFor(() => {
    expect(viewIn(pane).state.doc.toString()).toBe('text one')
    expect(document.activeElement).toBe(inPane(pane).querySelector(mode === 'source' ? '.cm-content' : 'article'))
  })
  pressKeys('Mod-1')
  await has('Left pane')
  failing.mockRejectedValueOnce('disk again')
  splitKey()
  await screen.findByText('disk again')
  pressKeys('Mod-2')
  await has('Right pane')
  // Loaded, it isn't asked for again.
  const asked = failing.mock.calls.length
  pressKeys('Mod-2')
  await pause()
  expect(failing.mock.calls.length).toBe(asked)
})

test.each<[string, () => unknown, () => HTMLElement]>([
  ['with no note open', () => {}, () => library().getByLabelText('New notebook')],
  ['on a locked note reached by key', async () => { await openAll('One', 'Two'); pressKeys('Mod-['); pressKeys('Mod-[') }, () => screen.getByLabelText('Password')],
  ['on a note that failed to load', async () => {
    await openAll('One')
    vi.spyOn(api, 'note').mockRejectedValue('disk')
    pressKeys('Mod-n')
    await screen.findByText('disk')
  }, () => library().getByLabelText('New notebook')],
])('a dialog and the palette give the keyboard back %s', async (_, go, place) => {
  threeNotes()
  vault.away.push('b')
  render(() => <App />)
  await library().findByText('Unfiled')
  await go()
  await pause()
  for (const keys of ['Mod-,', 'Mod-/', 'Mod-k']) {
    const from = place()
    from.focus()
    pressKeys(keys, from)
    expect(inDialog(), keys).toBe(true)
    esc()
    expect(document.activeElement, keys).toBe(from)
    await pause()
  }
})

/** The bar under a pane's title: what it says and its buttons. */
const linkBar = (pane = 'Left pane') => {
  const el = screen.queryByRole('region', { name: pane })?.querySelector<HTMLElement>('.rename-bar')
  return el ? { text: el.querySelector('span')!.textContent, buttons: within(el).queryAllByRole('button').map((b) => b.textContent), press: (name: string) => fireEvent.click(within(el).getByRole('button', { name })) } : undefined
}
const titleIn = (pane: string) => within(screen.getByRole('region', { name: pane })).getByLabelText('Title') as HTMLInputElement
const textIn = (pane: string) => EditorView.findFromDOM(screen.getByRole('region', { name: pane }).querySelector<HTMLElement>('.cm-editor')!)!
/** Types a title, letter by letter, and stays in it. */
const typeTitle = (field: HTMLInputElement, text: string) => {
  field.focus()
  for (let i = 1; i <= text.length; i++) fireEvent.input(field, { target: { value: text.slice(0, i) } })
}

test('after a rename the pane asks about the links to the old title, once the title is left', async () => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'New')
  // The window lost the focus, not the title.
  fireEvent.blur(title())
  await pause()
  expect(linkBar()).toBeUndefined()
  expect(calls('renamed')).toHaveLength(0)
  editor().focus()
  await waitFor(() => expect(linkBar()).toMatchObject({ text: '1 note links to “Old”.', buttons: ['Update Links', 'Not Now'] }))
  expect(calls('renamed').map((c) => c.args)).toEqual([{ id: 'a', oldTitle: 'Old' }])
  expect(screen.getByRole('region', { name: 'Left pane' }).querySelector('.rename-bar')!.getAttribute('role')).toBe('status')
  // By the keyboard: the button goes, and the note has the keyboard again.
  within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name: 'Not Now' }).focus()
  linkBar()!.press('Not Now')
  expect(linkBar()).toBeUndefined()
  expect(document.activeElement).toBe(editor().contentDOM)
  title().focus()
  editor().focus()
  await pause()
  expect(calls('renamed')).toHaveLength(1)
  expect(vault.notes.get('b')!.body).toBe('see [[Old]] now')
})

test('Update Links takes the typing in the other pane first, and shows both there; Undo keeps it', async () => {
  localStorage.setItem('waymark.mode.p2', 'source')
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] and then [[Old]]')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  pressKeys('\\')
  await screen.findByRole('region', { name: 'Right pane' })
  await openAll('Plan')
  await waitFor(() => expect(textIn('Right pane').state.doc.toString()).toContain('see'))
  typeTitle(titleIn('Left pane'), 'New')
  const right = textIn('Right pane')
  right.focus()
  await waitFor(() => expect(linkBar()?.text).toBe('1 note links to “Old”.'))
  expect(linkBar('Right pane')).toBeUndefined()
  vault.sync.calls.length = 0
  const at = right.state.doc.toString().indexOf(' and')
  right.dispatch({ changes: { from: at, insert: ', typed' }, selection: { anchor: at + 7 }, userEvent: 'input.type' })
  linkBar()!.press('Update Links')
  await waitFor(() => expect(right.state.doc.toString()).toBe('see [[New]], typed and then [[New]]'))
  expect(vault.sync.calls.map((c) => c.cmd).filter((c) => ['apply_edit', 'rename_links'].includes(c))).toEqual(['apply_edit', 'rename_links'])
  expect(vault.notes.get('b')!.body).toBe('see [[New]], typed and then [[New]]')
  expect(right.state.selection.main.head).toBe('see [[New]], typed'.length)
  expect(document.activeElement).toBe(right.contentDOM)
  expect(linkBar()).toMatchObject({ text: 'Updated 2 links', buttons: ['Undo'] })
  linkBar()!.press('Undo')
  expect(linkBar()).toBeUndefined()
  await waitFor(() => expect(right.state.doc.toString()).toBe('see [[Old]], typed and then [[Old]]'))
  expect(right.state.selection.main.head).toBe('see [[Old]], typed'.length)
})

test('with another note opened at once, the question is there, names both titles, and goes left with its pane', async () => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  seed('c', { title: 'Safe', locked: true })
  render(() => <App />)
  await openAll('Plan')
  pressKeys('\\')
  await screen.findByRole('region', { name: 'Right pane' })
  await openAll('Old')
  await waitFor(() => expect(titleIn('Right pane').value).toBe('Old'))
  typeTitle(titleIn('Right pane'), 'New')
  await openAll('Plan')
  await waitFor(() => expect(linkBar('Right pane')?.text).toBe("1 note links to “Old”, now “New”. Locked notes aren't checked."))
  expect(titleIn('Right pane').value).toBe('Plan')
  expect(linkBar()).toBeUndefined()
  pressKeys('\\')
  await waitFor(() => expect(screen.queryByRole('region', { name: 'Right pane' })).toBeNull())
  expect(linkBar()?.text).toContain('now “New”')
  // By the keyboard: the button goes, and the note has the keyboard again.
  within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name: 'Update Links' }).focus()
  linkBar()!.press('Update Links')
  await waitFor(() => expect(linkBar()?.text).toBe('Updated 1 link'))
  expect(document.activeElement).toBe(editor().contentDOM)
})

test('Always update changes the links also when the app closes with the cursor in the title', async () => {
  vault.rename.on = 'always'
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'New')
  await emit('waymark://quit')
  await waitFor(() => expect(calls('quit_ready').map((c) => c.args)).toEqual([{ lost: null }]))
  expect(vault.notes.get('b')!.body).toBe('see [[New]] now')
  expect(calls('rename_links')).toHaveLength(0)
  expect(linkBar()).toMatchObject({ text: 'Updated 1 link', buttons: ['Undo'] })
})

test('the bar waits for the mouse button and for a second press: it would move the text, and select what passes', async () => {
  seed('a', { title: 'Old' }, 'text')
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  const text = editor().scrollDOM
  vi.useFakeTimers({ shouldAdvanceTime: true })
  try {
    typeTitle(title(), 'New')
    fireEvent.mouseDown(text) // `buttons` can still say what it was before the event
    editor().focus()
    await vi.waitFor(() => expect(calls('renamed')).toHaveLength(1))
    await vi.advanceTimersByTimeAsync(1000)
    expect(linkBar()).toBeUndefined()
    fireEvent.mouseUp(text)
    await vi.advanceTimersByTimeAsync(300)
    fireEvent.mouseMove(text)
    expect(linkBar()).toBeUndefined()
    fireEvent.mouseDown(text, { detail: 2 })
    await vi.advanceTimersByTimeAsync(300)
    fireEvent.mouseUp(text)
    // A letter over the word that is selected now: the question neither comes sooner nor is lost.
    editor().dispatch({ changes: { from: 0, insert: 'x' }, userEvent: 'input.type' })
    await vi.advanceTimersByTimeAsync(300)
    expect(linkBar()).toBeUndefined()
    await vi.advanceTimersByTimeAsync(300)
    expect(linkBar()?.text).toBe('1 note links to “Old”.')
    // Nor does it go then: no link can hold this title, so the question ends.
    title().focus()
    fireEvent.input(title(), { target: { value: 'New]]' } })
    fireEvent.mouseDown(text)
    editor().focus()
    await vi.waitFor(() => expect(calls('renamed')).toHaveLength(2))
    await vi.advanceTimersByTimeAsync(1000)
    expect(linkBar()?.text).toBe('1 note links to “Old”.')
    fireEvent.blur(window) // let go in another app
    await vi.advanceTimersByTimeAsync(600)
    expect(linkBar()).toBeUndefined()
  } finally { vi.useRealTimers() }
})

test('Undo pressed before its time is over counts, and only what is pressed on the bar shows at once', async () => {
  vault.rename.on = 'always'
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  vi.useFakeTimers({ shouldAdvanceTime: true })
  try {
    typeTitle(title(), 'New')
    editor().focus()
    await vi.waitFor(() => expect(linkBar()?.text).toBe('Updated 1 link'))
    await vi.advanceTimersByTimeAsync(9_500)
    const undo = within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name: 'Undo' })
    fireEvent.mouseDown(undo)
    await vi.advanceTimersByTimeAsync(1000)
    fireEvent.mouseUp(undo)
    fireEvent.click(undo)
    await vi.waitFor(() => expect(vault.notes.get('b')!.body).toBe('see [[Old]] now'))
    await vi.advanceTimersByTimeAsync(50)
    expect(linkBar()).toBeUndefined()
  } finally { vi.useRealTimers() }
})

test.each(['Update Links', 'Not Now'])('two notes renamed, the second just now: %s about the first is no answer about the second', async (name) => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' })
  seed('c', { title: 'Both' }, '[[Old]] and [[Plan]]')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'New')
  await openAll('Plan')
  await waitFor(() => expect(linkBar()?.text).toBe('1 note links to “Old”, now “New”.'))
  await waitFor(() => expect(title().value).toBe('Plan'))
  vi.useFakeTimers({ shouldAdvanceTime: true })
  try {
    /** Leaves the title with a click in the text, and presses a button of the bar before the hold ends. */
    const leaveAndPress = async (to: string, name: string) => {
      const asked = calls('renamed').length, said = linkBar()?.text
      typeTitle(title(), to)
      fireEvent.mouseDown(editor().scrollDOM)
      editor().focus()
      fireEvent.mouseUp(editor().scrollDOM)
      await vi.waitFor(() => expect(calls('renamed')).toHaveLength(asked + 1))
      await vi.advanceTimersByTimeAsync(50)
      expect(linkBar()?.text).toBe(said)
      const button = within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name })
      fireEvent.mouseDown(button)
      fireEvent.mouseUp(button)
      fireEvent.click(button)
      await vi.advanceTimersByTimeAsync(100)
    }
    await leaveAndPress('Next', name)
    expect(vault.notes.get('c')!.body).toBe('[[Old]] and [[Plan]]')
    expect(linkBar()?.text).toBe('1 note links to “Plan”.')
    // The same note, asked about again: the press counts.
    await leaveAndPress('Next one', name)
    if (name === 'Not Now') expect(linkBar()).toBeUndefined()
    else await vi.waitFor(() => expect(vault.notes.get('c')!.body).toBe('[[Old]] and [[Next one]]'))
  } finally { vi.useRealTimers() }
})

test('the renamed note is deleted for good elsewhere: there is no question', async () => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'New')
  await openAll('Plan')
  await waitFor(() => expect(linkBar()?.text).toBe('1 note links to “Old”, now “New”.'))
  fireEvent.click(await screen.findByLabelText('Close New'))
  await waitFor(() => expect(tabs()).toEqual(['Plan']))
  const real = api.note, said: unknown[] = []
  vi.spyOn(api, 'note').mockImplementation(async (id) => { said.push(linkBar()?.text); return real(id) })
  vault.notes.delete('a')
  await emit('waymark://synced')
  await waitFor(() => expect(linkBar()).toBeUndefined())
  expect(said.join()).not.toContain('“”')
})

test('a word that an input method ends after the title was left is in the links too', async () => {
  vault.rename.on = 'always'
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'Ho')
  editor().focus()
  await waitFor(() => expect(vault.notes.get('b')!.body).toBe('see [[Ho]] now'))
  fireEvent.input(title(), { target: { value: 'Hộp' } })
  await waitFor(() => expect(vault.notes.get('b')!.body).toBe('see [[Hộp]] now'))
})

test('the question goes to the pane that shows a note', async () => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  pressKeys('\\')
  await screen.findByRole('region', { name: 'Right pane' })
  await openAll('Plan')
  await waitFor(() => expect(titleIn('Right pane').value).toBe('Plan'))
  typeTitle(titleIn('Left pane'), 'New')
  fireEvent.click(await within(screen.getByRole('region', { name: 'Left pane' })).findByLabelText('Close New'))
  await waitFor(() => expect(tabs()).toEqual([]))
  await waitFor(() => expect(linkBar('Right pane')?.text).toBe('1 note links to “Old”, now “New”.'))
})

test('the question names the title the note has now, also when another device gave it that', async () => {
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  typeTitle(title(), 'New')
  await openAll('Plan')
  await waitFor(() => expect(linkBar()?.text).toBe('1 note links to “Old”, now “New”.'))
  const n = vault.notes.get('a')!
  n.meta = { ...n.meta, title: 'Newest' }
  await emit('waymark://synced')
  await waitFor(() => expect(linkBar()?.text).toBe('1 note links to “Old”, now “Newest”.'))
})

test('a press on the bar leaves the other pane the one that is worked in', async () => {
  localStorage.setItem('waymark.mode.p2', 'source')
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  pressKeys('\\')
  await screen.findByRole('region', { name: 'Right pane' })
  await openAll('Plan')
  await waitFor(() => expect(titleIn('Right pane').value).toBe('Plan'))
  typeTitle(titleIn('Left pane'), 'New')
  fireEvent.mouseDown(screen.getByRole('region', { name: 'Right pane' }))
  textIn('Right pane').focus()
  fireEvent.mouseUp(textIn('Right pane').scrollDOM)
  await waitFor(() => expect(linkBar()).toBeTruthy())
  const button = within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name: 'Not Now' })
  expect(fireEvent.mouseDown(button)).toBe(false) // the keyboard stays where it is
  fireEvent.click(button)
  press('w')
  await waitFor(() => expect(tabs('Right pane')).not.toContain('Plan'))
  expect(tabs()).toEqual(['New'])
})

test('when the bar goes by itself, the note has the keyboard its button had, and only then', async () => {
  vault.rename.on = 'always'
  seed('a', { title: 'Old' })
  seed('b', { title: 'Plan' }, 'see [[Old]] now')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(title().value).toBe('Old'))
  vi.useFakeTimers({ shouldAdvanceTime: true })
  try {
    for (const [name, focused] of [['New', true], ['Newer', false]] as const) {
      typeTitle(title(), name)
      editor().focus()
      await vi.waitFor(() => expect(linkBar()?.text).toBe('Updated 1 link'))
      if (focused) within(document.querySelector<HTMLElement>('.rename-bar')!).getByRole('button', { name: 'Undo' }).focus()
      else editor().contentDOM.blur()
      await vi.advanceTimersByTimeAsync(10_500)
      expect(linkBar()).toBeUndefined()
      expect(document.activeElement).toBe(focused ? editor().contentDOM : document.body)
    }
  } finally { vi.useRealTimers() }
})

test('closing says when the last typing could not be saved', async () => {
  seed('a', { title: 'Old' }, 'text')
  render(() => <App />)
  await openAll('Old')
  await waitFor(() => expect(editor().state.doc.toString()).toBe('text'))
  vi.spyOn(api, 'applyEdit').mockRejectedValueOnce('disk full')
  editor().dispatch({ changes: { from: 0, insert: 'my ' }, userEvent: 'input.type' })
  await emit('waymark://quit')
  await waitFor(() => expect(calls('quit_ready').map((c) => c.args)).toEqual([{ lost: 'disk full' }]))
})

test('⌘K: When renaming a note… opens its setting', async () => {
  render(() => <App />)
  await palette('When renaming a note…')
  expect(await within(await screen.findByRole('dialog', { name: 'Settings' })).findByLabelText('When renaming a note')).toBeTruthy()
})
