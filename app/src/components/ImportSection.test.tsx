// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { api, type ImportIssue } from '../api'
import { installFakeVault } from '../test/fakeVault'
import ImportSection, { stopImport } from './ImportSection'

let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { localStorage.clear(); vault = installFakeVault() })
afterEach(() => { vi.useRealTimers(); cleanup(); clearMocks(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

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
const isBefore = (a: Element, b: Element) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING)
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
  vault.imports.one = () => { throw 'the folder Disk is no longer there' }
  show()
  pick('Markdown files')
  press('Choose Files…')
  await screen.findByText('Imported 0 new notes')
  expect(screen.getByText('Import stopped').parentElement!.textContent)
    .toBe("Import stopped the folder Disk is no longer there. The rest of these files weren't imported.")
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
  expect(button('Cancelling…').disabled).toBe(true)
  first.answer({ kind: 'created', noteId: 'n0', issues: [] })
  await screen.findByText('Imported 1 new note')
  expect(screen.getByText("Cancelled. The rest wasn't imported.")).toBeTruthy()
  expect(calls('import_one')).toHaveLength(1)
  // The next one isn't.
  await pressWhenReady('Done')
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
  expect(screen.queryByText(/Cancelled/)).toBeNull()
})

test('a cancel that comes after the last note left nothing out', async () => {
  show()
  await chooseFolder()
  const last = held()
  vault.imports.one = (i) => (i < 2 ? { kind: 'alreadyImported' } : last.promise)
  press('Import 3 Notes')
  await screen.findByText('2 of 3 notes')
  press('Cancel')
  last.answer({ kind: 'alreadyImported' })
  await screen.findByText('Imported 0 new notes')
  expect(screen.queryByText(/Cancelled/)).toBeNull()
})

/** `waymark://quit` waits for it, and Rust waits 5 seconds for that. */
test('closing leaves a note that hangs, and still writes the log', async () => {
  vault.imports.one = (i) => (i ? new Promise(() => {}) : { kind: 'created', noteId: 'n0', issues: issues(1) })
  show()
  await stopImport() // nothing runs
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('1 of 3 notes')
  vi.useFakeTimers()
  let over = false
  void stopImport().then(() => { over = true })
  await vi.advanceTimersByTimeAsync(1900)
  expect([over, calls('import_log').length]).toEqual([false, 0]) // it may only be slow
  await vi.advanceTimersByTimeAsync(200)
  expect(over).toBe(true)
  expect(calls('import_log')).toEqual([{ created: 1, issues: [
    { noteTitle: 'Import stopped', message: 'Waymark was closing. Import again to go on: notes already here are skipped.', noteId: null }, issues(1)[0],
  ] }])
  expect(calls('import_one')).toHaveLength(2)
})

test.each([0, 2])('closing in the middle says so in the log, with %i other issues', async (n) => {
  const slow = held()
  vault.imports.scan.issues = issues(n)
  vault.imports.one = (i) => (i ? slow.promise : { kind: 'created', noteId: 'n0', issues: [] })
  show()
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('1 of 3 notes')
  const closing = stopImport()
  slow.answer({ kind: 'created', noteId: 'n1', issues: [] })
  await closing
  expect(calls('import_log')).toEqual([{ created: 2, issues: [
    { noteTitle: 'Import stopped', message: 'Waymark was closing. Import again to go on: notes already here are skipped.', noteId: null }, ...issues(n),
  ] }])
})

test('closing at the last note cuts nothing short', async () => {
  const last = held()
  vault.imports.one = (i) => (i < 2 ? { kind: 'alreadyImported' } : last.promise)
  show()
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('2 of 3 notes')
  const closing = stopImport()
  last.answer({ kind: 'alreadyImported' })
  await closing
  expect(calls('import_log')).toEqual([])
})

test('closing waits 4 seconds at most, also for the log', async () => {
  Object.assign(vault.imports.scan, { version: '5.11.0', issues: issues(1) })
  vault.imports.image = () => new Promise(() => {}) // Inkdrop hangs
  vi.spyOn(api, 'importLog').mockReturnValue(new Promise(() => {})) // and so does the disk
  show()
  await connect()
  await pressWhenReady('Import 3 Notes')
  await waitFor(() => expect(calls('import_image')).toHaveLength(1))
  vi.useFakeTimers()
  let over = false
  void stopImport().then(() => { over = true })
  await vi.advanceTimersByTimeAsync(10)
  expect(api.importLog).toHaveBeenCalledTimes(1) // an image isn't waited for
  await vi.advanceTimersByTimeAsync(3900)
  expect(over).toBe(false)
  await vi.advanceTimersByTimeAsync(100)
  expect(over).toBe(true)
})

test('closing while notes are only read waits for nothing', async () => {
  vault.imports.wait = new Promise(() => {})
  show()
  await connect()
  await stopImport()
  expect(calls('import_log')).toEqual([])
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
  vault.imports.scan.issues = issues(1)
  show()
  await chooseFolder()
  const make = vault.imports.one
  vault.imports.one = (i) => { if (i === 1) throw 'the folder notes is no longer there'; return make(i) }
  press('Import 3 Notes')
  await screen.findByText('Imported 1 new note')
  expect(screen.getByText('Import stopped').parentElement!.textContent)
    .toBe('Import stopped the folder notes is no longer there. Import again to go on: notes already here are skipped.')
  expect(calls('import_one')).toHaveLength(2)
  // First, also in the log: others can be many.
  expect(screen.getAllByRole('listitem')[0].textContent).toMatch(/^Import stopped/)
  expect(calls('import_log')[0]).toMatchObject({ created: 1, issues: [{ noteTitle: 'Import stopped' }, issues(1)[0]] })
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
  vault.imports.found.alreadyImported = 1
  await connect()
  const box = await screen.findByLabelText<HTMLInputElement>("Include notes in Inkdrop's Trash (2)")
  expect(box.checked).toBe(false)
  fireEvent.click(box)
  expect(screen.getByText(/Already imported/).parentElement!.textContent).toContain('Only the 4 new notes are added.')
  press('Import 4 Notes')
  await screen.findByText('Imported 5 new notes')
  expect(calls('import_one').slice(3).map((c) => [c.index, c.options.includeTrashed])).toEqual([0, 1, 2, 3, 4].map((i) => [i, true]))
  // Asked for once, not from now on.
  await pressWhenReady('Done')
  await connect()
  expect((await screen.findByLabelText<HTMLInputElement>("Include notes in Inkdrop's Trash (2)")).checked).toBe(false)
})

const text = (s: string) => new TextEncoder().encode(s).buffer
/** A web view that gives every image this size. Returns what is drawn. */
const stubImage = (naturalWidth: number, naturalHeight: number) => {
  const drawn = vi.fn()
  vi.stubGlobal('Image', class {
    naturalWidth = naturalWidth; naturalHeight = naturalHeight; onload!: () => void; onerror!: () => void
    set src(url: string) { setTimeout(() => (url.includes('broken') ? this.onerror() : this.onload())) }
  })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: drawn } as never)
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (this: HTMLCanvasElement, done, kind) {
    done({ arrayBuffer: async () => text(`${kind} ${this.width}x${this.height}`.padEnd(33) + 'its lines') } as Blob)
  })
  return drawn
}
/** What a picture says it is. All say behind their header that they are to be shown at half their size: 144 dots an inch. */
const said = (png: Uint8Array) => {
  expect([...png.subarray(33, 54)]).toEqual([0, 0, 0, 9, 112, 72, 89, 115, 0, 0, 22, 37, 0, 0, 22, 37, 1, 73, 82, 36, 240])
  expect(new TextDecoder().decode(png.subarray(54))).toBe('its lines')
  return new TextDecoder().decode(png.subarray(0, 33)).trim()
}
/** An import of one note of Inkdrop's with these files: what `import_one` got for them. */
const importFiles = async (files: ArrayBuffer[]) => {
  vault.imports.scan = { ...vault.imports.scan, version: '5.11.0', count: 1 }
  vault.imports.found.notes = 1
  vault.imports.attachments = files.length
  vault.imports.image = (n) => files[n]
  show()
  await connect()
  await pressWhenReady('Import 1 Note')
  await screen.findByText('Imported 1 new note')
  return calls('import_one')[0].images as (Uint8Array | null)[]
}

test('an SVG of Inkdrop is drawn, and what the web view can\'t draw is left to be listed', async () => {
  const drawn = stubImage(300, 150)
  const images = await importFiles([text('<svg xmlns="http://www.w3.org/2000/svg"/>'), text('\0\0\0\x18ftypheic'), new ArrayBuffer(0), text('<svg broken'),
    // The web view loads nothing, so another file would only be missing.
    text('<svg xmlns="http://www.w3.org/2000/svg"><image\nhref = "map.png"/></svg>'), text('<svg><image xlink:href="http://example.com/a.png"/></svg>'),
    text('<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/png;base64,iVBORw0KGgo="/><a href="x"/></svg>')])
  expect(calls('import_image')).toEqual([0, 1, 2, 3, 4, 5, 6].map((attachment) => ({ scanId: 7, index: 0, attachment })))
  expect(said(images[0]!)).toBe('image/png 600x300')
  expect(images.slice(1, 6)).toEqual([null, null, null, null, null])
  expect(said(images[6]!)).toBe('image/png 600x300')
  expect(drawn.mock.calls.map((c) => c.slice(1))).toEqual([[0, 0, 600, 300], [0, 0, 600, 300]]) // all of it
})

test('an SVG made to be slow is not', async () => {
  stubImage(300, 150)
  const start = performance.now()
  await importFiles([text('<svg>' + '<image '.repeat(40_000))])
  expect(performance.now() - start).toBeLessThan(5000) // it took 20 seconds, on the thread that draws the window
})

// Without a size of its own the web view gives an SVG 300 pixels: too few to read a large drawing.
test.each<[string, number, number, string | null]>([
  ['width="100%" viewBox="0 0 1234 567"', 300, 137, '2468x1134'],
  ['viewBox="0, 0, 1200, 800"', 300, 200, '2400x1600'],
  ['width="auto" height="" viewBox=" 0 0 1200 800 "', 300, 200, '2400x1600'],
  ['width="300" height="150"', 300, 150, '600x300'],
  // An icon says how large it is, whatever its own units are.
  ['width="24" height="24" viewBox="0 0 1024 1024"', 24, 24, '48x48'],
  ['height="1.5em" viewBox="0 0 1024 1024"', 24, 24, '48x48'],
  ['width="8000" height="4000"', 8000, 4000, '8192x4096'],
  ['viewBox="0 0 1 1"', 150, 150, '300x300'],
  ['viewBox="0 0 1e7 1e7"', 150, 150, '8192x8192'],
  // Larger ones the web view draws wrong, or not at all.
  ['viewBox="0 0 1e9 1e9"', 150, 150, null],
  ['viewBox="0 0 5 1e8"', 150, 150, null],
  ['width="300" height="150" viewBox="0 0 1e8 5e7"', 300, 150, null],
  ['viewBox="0 0 200000 100000"', 300, 150, '8192x4096'],
  // The web view draws one with a wrong viewBox as if it had none.
  ['viewBox="none"', 300, 150, '600x300'],
  ['viewBox="0 0 1000"', 300, 150, '600x300'],
  ['viewBox="0 0 1000 -5"', 300, 150, '600x300'],
  // It draws nothing of this one.
  ['viewBox="0 0 0 0"', 300, 150, null],
])('an SVG with %s is large enough to read', async (attributes, width, height, size) => {
  stubImage(width, height)
  const [png] = await importFiles([text(`<svg xmlns="http://www.w3.org/2000/svg" ${attributes}><path d="M0 0"/></svg>`)])
  expect(png && said(png)).toBe(size && `image/png ${size}`)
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
  expect(isBefore(button('Show Import Log'), screen.getAllByRole('listitem')[0])).toBe(true)
  expect(calls('import_log')).toHaveLength(1)
  expect(calls('import_log')[0].created).toBe(2)
  expect(calls('import_log')[0].issues).toHaveLength(250)
  fireEvent.click(within(screen.getAllByRole('listitem')[1]).getByRole('button', { name: 'Open Note 1' }))
  expect(opened).toHaveBeenLastCalledWith('i1')
  await pressWhenReady('Show Import Log')
  expect(opened).toHaveBeenLastCalledWith('log')
  expect(calls('import_log')).toHaveLength(1)
})

test('the preview lists 200 things to check, under its buttons', async () => {
  vault.imports.scan.issues = issues(5000)
  show()
  await chooseFolder()
  expect(screen.getByText('5,000 things to check')).toBeTruthy()
  expect(screen.getAllByRole('listitem')).toHaveLength(200)
  expect(screen.getByText('and 4,800 more')).toBeTruthy()
  expect(isBefore(button('Import 3 Notes'), screen.getAllByRole('listitem')[0])).toBe(true)
})

test("the system's own words are for the log", async () => {
  const gone = "The file isn't there any more."
  const unread = "The file can't be read."
  const cases = [
    ['File not read: No such file or directory (os error 2)', gone],
    ['File not read: Das System kann den Pfad nicht finden. (os error 3)', gone],
    ['File not read: Permission denied (os error 13)', unread],
    ['Folder not read: Permission denied (os error 13)', "The folder can't be read."],
    ['Folder not read: it is more than 64 folders deep', 'Folder not read: it is more than 64 folders deep'],
    ['Image not imported: a.png (it is a symbolic link)', 'Image not imported: a.png (it is a symbolic link)'],
    ['Image not imported: a.heic (invalid: only PNG, JPEG, GIF and WebP images can be added)', 'Image not imported: a.heic (only PNG, JPEG, GIF and WebP images can be added)'],
    ['invalid: the note is too large', 'the note is too large'],
  ]
  vault.imports.scan.issues = cases.map(([message]) => ({ noteTitle: 'x', message, noteId: null }))
  const full = 'io: No space left on device (os error 28)'
  vault.imports.one = () => { throw full }
  show()
  await chooseFolder()
  const rows = () => screen.getAllByRole('listitem').map((l) => l.textContent)
  expect(rows()).toEqual(cases.map(([, shown]) => `x ${shown}`))
  press('Import 3 Notes')
  await screen.findByText('Imported 0 new notes')
  expect(rows()[0]).toBe('Import stopped The disk is full. Import again to go on: notes already here are skipped.')
  expect(calls('import_log')[0].issues.map((i: ImportIssue) => i.message)).toEqual([`${full}. Import again to go on: notes already here are skipped.`, ...cases.map(([m]) => m)])

  vault.imports.one = () => { throw 'io: Permission denied (os error 13)' }
  vault.imports.logError = full
  await pressWhenReady('Done')
  await chooseFolder()
  press('Import 3 Notes')
  expect((await screen.findByRole('alert')).textContent).toBe("Couldn't save the import log: The disk is full.")
  expect(rows()[0]).toBe("Import stopped The note can't be saved. Import again to go on: notes already here are skipped.")
})

test('a stop of Inkdrop says once how to go on, and the log says all', async () => {
  const goOn = 'Import again to go on: notes already here are skipped.'
  for (const why of ['Inkdrop gives no images. Check Inkdrop, or import again to go on without them', 'Inkdrop stopped answering. Check Inkdrop, then import again to go on']) {
    vault.imports.one = () => { throw `At “Kyoto”: ${why}` }
    show()
    await chooseFolder()
    press('Import 3 Notes')
    await screen.findByText('Imported 0 new notes')
    expect(screen.getByRole('listitem').textContent).toBe(`Import stopped At “Kyoto”: ${why}.`)
    expect(calls('import_log').slice(-1)[0].issues[0].message).toBe(`At “Kyoto”: ${why}. ${goOn}`)
    cleanup()
  }
})

test('a folder that can\'t be read says so, until something else is chosen', async () => {
  vault.sync.pickedFolder = '/notes'
  show()
  pick('Markdown files')
  for (const [refused, said] of [['io: No such file or directory (os error 2)', "The folder isn't there any more."], ['io: Access is denied. (os error 5)', "The folder can't be read."]]) {
    vault.imports.refuse = refused
    await pressWhenReady('Choose Folder…')
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe(said))
  }
  pick('Obsidian vault')
  expect(screen.queryByRole('alert')).toBeNull()
})

test('reading is announced, until it is over', async () => {
  const reading = held<void>()
  vault.imports.wait = reading.promise
  show()
  await connect()
  await waitFor(() => expect(screen.getAllByRole('status').map((e) => e.textContent)).toContain('Reading your notes…'))
  reading.answer()
  await screen.findByRole('button', { name: 'Import 3 Notes' })
  expect(screen.queryByText('Reading your notes…')).toBeNull()
})

test('the preview names recordings and possible doubles', async () => {
  Object.assign(vault.imports.found, { recordings: 1, possibleDuplicates: 2 })
  show()
  await chooseFolder()
  expect(screen.getByText('Also 1 recording.')).toBeTruthy()
  expect(screen.getByText('2 notes may duplicate notes already in Waymark (same title and date).')).toBeTruthy()
})

test('an import whose preview fails is let go by the next', async () => {
  vi.spyOn(api, 'importPreview').mockRejectedValueOnce('sqlite: disk I/O error')
  vault.sync.pickedFolder = '/notes'
  show()
  pick('Markdown files')
  press('Choose Folder…')
  await screen.findByRole('alert')
  expect(calls('import_drop')).toEqual([])
  vault.imports.scan = { ...vault.imports.scan, scanId: 8 }
  await chooseFolder()
  expect(calls('import_drop')).toEqual([{ scanId: 7 }])
})

test('an import that can\'t be let go is still done', async () => {
  vi.spyOn(api, 'importDrop').mockRejectedValue('gone')
  show()
  await chooseFolder()
  press('Import 3 Notes')
  await screen.findByText('Imported 3 new notes')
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
