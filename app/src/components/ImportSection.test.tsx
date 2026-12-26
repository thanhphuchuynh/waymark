// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { ImportIssue } from '../api'
import { installFakeVault } from '../test/fakeVault'
import ImportSection from './ImportSection'

let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { localStorage.clear(); vault = installFakeVault() })
afterEach(() => { cleanup(); clearMocks(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

const show = () => {
  const seen = { block: [] as unknown[], opened: vi.fn() }
  const { unmount } = render(() => <ImportSection onBlock={(b) => seen.block.push(b)} onOpen={seen.opened} />)
  return { ...seen, unmount }
}
const calls = (cmd: string) => vault.sync.calls.filter((c) => c.cmd === cmd).map((c) => c.args)
const button = (name: string | RegExp) => screen.getByRole('button', { name }) as HTMLButtonElement
const press = (name: string | RegExp) => fireEvent.click(button(name))
/** Once what came before it is done: until then it is dimmed. */
const pressWhenReady = async (name: string | RegExp) => {
  await waitFor(() => expect(button(name).disabled).toBe(false))
  press(name)
}
const pick = (source: string) => fireEvent.click(screen.getByRole('radio', { name: source }))
const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement
const type = (label: string, value: string) => fireEvent.input(field(label), { target: { value } })
const issues = (n: number): ImportIssue[] => Array.from({ length: n }, (_, i) => ({ noteTitle: `Note ${i}`, message: 'Image not found: a.png', noteId: `i${i}` }))
/** A call that answers when told to. */
const held = <T,>() => { let answer!: (v: T) => void; const promise = new Promise<T>((a) => { answer = a }); return { promise, answer } }

const chooseFolder = async () => {
  vault.sync.pickedFolder = '/notes'
  pick('Markdown files')
  press('Choose Folder…')
  await waitFor(() => expect(button(/^Import \d+ Note/).disabled).toBe(false))
}
const connect = async (password = 'hunter2-9c1d') => {
  type('Username', 'me'); type('Password', password)
  press('Continue')
}

test('a folder goes from choose to done', async () => {
  vault.imports.found.alreadyImported = 1
  const { block, opened } = show()
  await chooseFolder()
  expect(calls('plugin:dialog|open')[0].options).toMatchObject({ directory: true })
  expect(calls('import_folder')).toEqual([{ path: '/notes' }])
  expect(['notes', 'notebooks', 'tags', 'images'].map((what) => screen.getByText(what).previousSibling!.textContent)).toEqual(['3', '2', '5', '4'])
  expect(screen.getByText(/Already imported 1 of these/).parentElement!.textContent)
    .toBe('Already imported 1 of these. Only the 2 new notes are added. Notes you changed in Waymark are never overwritten.')
  expect(screen.queryByLabelText(/Trash/)).toBeNull()

  const answers = [held(), held(), held()]
  vault.imports.one = (i) => answers[i].promise
  press('Import 2 Notes')
  const bar = await screen.findByRole<HTMLProgressElement>('progressbar', { name: 'Importing' })
  expect([bar.value, bar.max]).toEqual([0, 3])
  expect(block.slice(-1)).toEqual(['busy'])
  for (const [i, a] of answers.entries()) {
    a.answer(i === 1 ? { kind: 'alreadyImported' } : { kind: 'created', noteId: `n${i}`, issues: [] })
    if (i < 2) await waitFor(() => expect(bar.value).toBe(i + 1))
  }
  await screen.findByText('Imported 2 new notes')
  expect(screen.getByText('The other 1 was already here.')).toBeTruthy()
  const options = { rootName: 'From notes', keepDates: true, includeTrashed: false }
  expect(calls('import_one')).toEqual([0, 1, 2].map((index) => ({ scanId: 7, index, options, images: [] })))
  // The images of a folder are read where they are.
  expect(calls('import_image')).toEqual([])
  expect(calls('import_log')).toEqual([])
  expect(block.slice(-1)).toEqual([false])
  expect(opened).not.toHaveBeenCalled()
  await pressWhenReady('Done')
  expect(button('Choose Folder…')).toBeTruthy()
})

test('Import 3 Notes says so, at the top level and without dates if asked', async () => {
  show()
  await chooseFolder()
  fireEvent.click(field('At the top level, next to my notebooks'))
  fireEvent.click(field('Keep created and edited dates'))
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  expect(calls('import_one')[0].options).toEqual({ rootName: null, keepDates: false, includeTrashed: false })
})

test('single files are imported at once', async () => {
  vault.sync.pickedFiles = ['/a.md', '/b/c.txt']
  vault.imports.scan.issues = issues(1)
  show()
  pick('Markdown files')
  press('Choose Files…')
  await screen.findByText('Imported 3 new notes')
  expect(calls('plugin:dialog|open')[0].options).toMatchObject({ multiple: true })
  expect(calls('import_files')).toEqual([{ paths: ['/a.md', '/b/c.txt'] }])
  expect(calls('import_preview')).toEqual([])
  expect(calls('import_one')[0].options.rootName).toBeNull()
  expect(screen.getByText('1 thing to check')).toBeTruthy()
})

/** They have no id: those that are here would come a second time. */
test('single files that stop are not to be imported again', async () => {
  vault.sync.pickedFiles = ['/a.md']
  vault.imports.one = () => { throw 'io: No space left on device' }
  show()
  pick('Markdown files')
  press('Choose Files…')
  await screen.findByText('Imported 0 new notes')
  expect(screen.getByText('Import stopped').parentElement!.textContent)
    .toBe("Import stopped io: No space left on device. The rest of these files weren't imported.")
})

test('nothing happens when no folder is chosen', async () => {
  vault.sync.pickedFolder = null
  const { block } = show()
  pick('Obsidian vault')
  press('Choose Vault…')
  await waitFor(() => expect(block.slice(-1)).toEqual([false]))
  expect(calls('import_folder')).toEqual([])
  expect(button('Choose Vault…').disabled).toBe(false)
})

test('cancel stops before the next note', async () => {
  show()
  await chooseFolder()
  const first = held()
  vault.imports.one = () => first.promise
  press('Import 3 Notes')
  await screen.findByRole('progressbar')
  press('Cancel')
  first.answer({ kind: 'created', noteId: 'n0', issues: [] })
  await screen.findByText('Imported 1 new note')
  expect(calls('import_one')).toHaveLength(1)
})

test("cancel doesn't wait for an image under way", async () => {
  vault.imports.scan.version = '5.11.0'
  vault.imports.image = () => new Promise(() => {})
  show()
  await connect()
  await pressWhenReady('Import 3 Notes')
  await waitFor(() => expect(calls('import_image')).toHaveLength(1))
  press('Cancel')
  await screen.findByText('Imported 0 new notes')
  expect(calls('import_one')).toEqual([])
})

test('a stopped import says how to go on', async () => {
  show()
  await chooseFolder()
  const make = vault.imports.one
  vault.imports.one = (i) => { if (i === 1) throw 'the folder notes is no longer there'; return make(i) }
  press('Import 3 Notes')
  await screen.findByText('Imported 1 new note')
  expect(screen.getByText('Import stopped').parentElement!.textContent)
    .toBe('Import stopped the folder notes is no longer there. Import again to go on: notes already here are skipped.')
  expect(calls('import_one')).toHaveLength(2)
  expect(calls('import_log')[0]).toMatchObject({ created: 1, issues: [{ noteTitle: 'Import stopped' }] })
  await waitFor(() => expect(calls('import_drop')).toEqual([{ scanId: 7 }]))
})

test("inkdrop's password leaves with the request", async () => {
  const everywhere = () => JSON.stringify([{ ...localStorage }, calls('settings_set'), document.body.innerHTML, vault.sync.calls.filter((c) => c.cmd !== 'import_inkdrop')])
  vault.imports.refuse = 'Username or password is wrong'
  show()
  expect(field('Address').value).toBe('http://localhost:19840')
  expect(field('Password').type).toBe('password')
  expect(button('Continue').disabled).toBe(true)
  type('Username', 'me')
  fireEvent.keyDown(field('Username'), { key: 'Enter' }) // not without a password
  type('Password', 'hunter2-9c1d')
  fireEvent.keyDown(field('Password'), { key: 'Enter' })
  expect(field('Password').value).toBe('')
  expect((await screen.findByRole('alert')).textContent).toBe('Username or password is wrong')
  await waitFor(() => expect(document.activeElement).toBe(field('Password')))
  expect(field('Password').value).toBe('')
  expect(button('Continue').disabled).toBe(true)
  expect(field('Username').value).toBe('me')

  vault.imports.refuse = ''
  vault.imports.scan.version = '5.11.0'
  await connect()
  expect(field('Password').value).toBe('')
  expect(await screen.findByText('Connected to Inkdrop 5.11.0 · 3 notes found')).toBeTruthy()
  expect(screen.queryByRole('alert')).toBeNull()
  const sent = { address: 'http://localhost:19840', user: 'me', password: 'hunter2-9c1d' }
  expect(calls('import_inkdrop')).toEqual([sent, sent])
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  await pressWhenReady('Done')
  expect(field('Password').value).toBe('')
  expect(everywhere()).not.toContain('hunter2')
})

test('the password is forgotten with the source', () => {
  show()
  type('Password', 'hunter2-9c1d')
  press('Import an exported Markdown folder instead')
  expect(button('Choose Folder…')).toBeTruthy()
  pick('Inkdrop')
  expect(field('Password').value).toBe('')
})

test('the trash of Inkdrop is only walked when asked', async () => {
  Object.assign(vault.imports.scan, { version: '5.11.0', trashed: 2 })
  show()
  await connect()
  await pressWhenReady('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  expect(calls('import_one').map((c) => [c.index, c.options.includeTrashed])).toEqual([[0, false], [1, false], [2, false]])
  await pressWhenReady('Done')
  await connect()
  const box = await screen.findByLabelText<HTMLInputElement>("Include notes in Inkdrop's Trash (2)")
  expect(box.checked).toBe(false)
  fireEvent.click(box)
  press('Import 5 Notes')
  await screen.findByText('Imported 5 new notes')
  expect(calls('import_one').slice(3).map((c) => [c.index, c.options.includeTrashed])).toEqual([0, 1, 2, 3, 4].map((i) => [i, true]))
  // Asked for once, not from now on.
  await pressWhenReady('Done')
  await connect()
  expect((await screen.findByLabelText<HTMLInputElement>("Include notes in Inkdrop's Trash (2)")).checked).toBe(false)
})

test('an SVG of Inkdrop is drawn, and what the web view can\'t draw is left to be listed', async () => {
  const text = (s: string) => new TextEncoder().encode(s).buffer
  const files = [text('<svg xmlns="http://www.w3.org/2000/svg"/>'), text('\0\0\0\x18ftypheic'), new ArrayBuffer(0), text('<svg broken')]
  vault.imports.scan.version = '5.11.0'
  vault.imports.scan.count = 1
  vault.imports.found.notes = 1
  vault.imports.attachments = files.length
  vault.imports.image = (n) => files[n]
  const drawn = vi.fn()
  vi.stubGlobal('Image', class {
    naturalWidth = 300; naturalHeight = 150; onload!: () => void; onerror!: () => void
    set src(url: string) { setTimeout(() => (url.includes('broken') ? this.onerror() : this.onload())) }
  })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: drawn } as never)
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (this: HTMLCanvasElement, done, kind) {
    done({ arrayBuffer: async () => text(`${kind} ${this.width}x${this.height}`) } as Blob)
  })
  show()
  await connect()
  await pressWhenReady('Import 1 Note')
  await screen.findByText('Imported 1 new note')
  expect(calls('import_image')).toEqual([0, 1, 2, 3].map((attachment) => ({ scanId: 7, index: 0, attachment })))
  const { images } = calls('import_one')[0]
  expect(new TextDecoder().decode(images[0])).toBe('image/png 600x300')
  expect(images.slice(1)).toEqual([null, null, null])
  expect(drawn).toHaveBeenCalledTimes(1)
})

test('things to check are listed and logged', async () => {
  const { opened } = show()
  await chooseFolder()
  vault.imports.one = (i) => i === 2 ? { kind: 'failed', issue: { noteTitle: '', message: 'over 10 MB', noteId: null } } : { kind: 'created', noteId: `n${i}`, issues: i ? issues(249) : [] }
  press('Import 3 Notes')
  await screen.findByText('Imported 2 new notes')
  expect(screen.getByText('250 things to check')).toBeTruthy()
  expect(screen.getAllByRole('listitem')).toHaveLength(200)
  expect(screen.getByText('and 50 more in the import log')).toBeTruthy()
  expect(calls('import_log')).toHaveLength(1)
  expect(calls('import_log')[0].created).toBe(2)
  expect(calls('import_log')[0].issues).toHaveLength(250)
  fireEvent.click(within(screen.getAllByRole('listitem')[1]).getByRole('button', { name: 'Open Note 1' }))
  expect(opened).toHaveBeenLastCalledWith('i1')
  await pressWhenReady('Show Import Log')
  expect(opened).toHaveBeenLastCalledWith('log')
  expect(calls('import_log')).toHaveLength(1)
})

test('without a log everything is on screen', async () => {
  show()
  await chooseFolder()
  vault.imports.logError = 'disk full'
  vault.imports.one = (i) => ({ kind: 'created', noteId: `n${i}`, issues: i ? [] : issues(201) })
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  expect((await screen.findByRole('alert')).textContent).toBe("Couldn't save the import log: disk full")
  expect(screen.getAllByRole('listitem')).toHaveLength(201)
  expect(screen.queryByText(/more in the import log/)).toBeNull()
  expect(screen.queryByRole('button', { name: 'Show Import Log' })).toBeNull()
})

test('what only the reading found is shown before and after', async () => {
  vault.imports.scan.issues = [{ noteTitle: 'Big.md', message: 'over 10 MB', noteId: null }]
  vault.imports.found.notes = vault.imports.scan.count = 0
  show()
  pick('Markdown files')
  vault.sync.pickedFolder = '/notes'
  press('Choose Folder…')
  expect((await screen.findByRole('listitem')).textContent).toBe('Big.md over 10 MB')
  expect(button('Import 0 Notes').disabled).toBe(true)
  await pressWhenReady('Back')
  vault.imports.found.notes = vault.imports.scan.count = 3
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  expect(screen.getByRole('listitem').textContent).toBe('Big.md over 10 MB')
  expect(calls('import_log')).toHaveLength(1)
})

test('the import is let go', async () => {
  const { unmount } = show()
  const dropped = () => calls('import_drop').length
  await chooseFolder()
  expect(dropped()).toBe(0)
  press('Back')
  expect(dropped()).toBe(1)
  await chooseFolder()
  pick('Obsidian vault')
  expect(dropped()).toBe(2)
  expect(button('Choose Vault…')).toBeTruthy()
  await chooseFolder()
  unmount()
  expect(dropped()).toBe(3)
})

test('an import that comes too late is let go, too', async () => {
  const late = held<void>()
  vault.imports.wait = late.promise
  const { unmount } = show()
  await connect()
  await waitFor(() => expect(calls('import_inkdrop')).toHaveLength(1))
  unmount()
  expect(calls('import_drop')).toEqual([])
  late.answer()
  await waitFor(() => expect(calls('import_drop')).toEqual([{ scanId: 7 }]))
  expect(calls('import_preview')).toEqual([])
})

test('the keyboard goes along from step to step', async () => {
  show()
  await chooseFolder()
  const step = (name: string) => waitFor(() => expect(document.activeElement).toBe(screen.getByRole('group', { name })))
  await step('What was found')
  const answers = [held(), held()]
  vault.imports.one = (i) => answers[Math.min(i, 1)].promise
  press('Import 3 Notes')
  await step('Importing')
  // The source can't be changed under it.
  expect(screen.getByRole('radio', { name: 'Inkdrop' }).matches(':disabled')).toBe(true)
  button('Cancel').focus()
  answers[0].answer({ kind: 'alreadyImported' })
  await screen.findByText('1 of 3 notes')
  expect(document.activeElement).toBe(button('Cancel'))
  answers[1].answer({ kind: 'alreadyImported' })
  await screen.findByText('Imported 0 new notes')
  await step('Imported 0 new notes')
})
