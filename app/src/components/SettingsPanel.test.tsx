// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { createSignal } from 'solid-js'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { api, type LockStatus, type NoteSummary } from '../api'
import { loadSettings, settings, updateSettings } from '../lib/settings'
import { installFakeVault } from '../test/fakeVault'
import SettingsPanel, { type Section } from './SettingsPanel'

let vault: ReturnType<typeof installFakeVault>
let lock: LockStatus
beforeEach(async () => {
  vault = installFakeVault()
  lock = { set_up: false, unlocked: false, keys: [] }
  vi.spyOn(api, 'lockStatus').mockImplementation(async () => lock)
  vi.spyOn(api, 'lockBlockers').mockResolvedValue([])
  await loadSettings()
})
afterEach(() => { cleanup(); clearMocks(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

const show = (start: Section, templates: () => NoteSummary[] = () => [], dailyTemplate: string | null = null) => {
  const seen = { closed: 0, daily: vi.fn(), opened: vi.fn() }
  render(() => <SettingsPanel start={start} onClose={() => seen.closed++} onOpen={seen.opened} templates={templates()} dailyTemplate={dailyTemplate} onDailyTemplate={seen.daily} />)
  return seen
}
const template = (id: string, title: string): NoteSummary =>
  ({ meta: { id, title, notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 0, template: true }, snippet: '' })
const dialog = () => screen.getByRole('dialog', { name: 'Settings' })
const nav = () => within(screen.getByRole('navigation', { name: 'Settings sections' }))
const button = (name: string) => screen.getByRole('button', { name }) as HTMLButtonElement
const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement
const type = (label: string, value: string) => fireEvent.input(screen.getByLabelText(label), { target: { value } })
const saves = () => vault.sync.calls.filter((c) => c.cmd === 'settings_set').map((c) => c.args.patch)
const ways = [
  () => fireEvent.keyDown(window, { key: 'Escape' }),
  () => fireEvent.mouseDown(dialog().parentElement!),
  () => fireEvent.click(button('Close')),
]
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))

test('it takes the focus, lists its sections and closes three ways', async () => {
  const seen = show('about')
  expect(dialog().getAttribute('aria-modal')).toBe('true')
  expect(dialog().contains(document.activeElement)).toBe(true)
  expect(nav().getAllByRole('button').map((b) => b.textContent)).toEqual(['General', 'Editor', 'Keyboard', 'Sync', 'Agents', 'Import', 'Export', 'About'])
  expect(nav().getByText('About').closest('button')!.getAttribute('aria-current')).toBe('page')
  fireEvent.click(nav().getByText('Editor'))
  expect(screen.getByRole('heading', { name: 'Editor' })).toBeTruthy()
  expect(nav().getAllByRole('button').filter((b) => b.hasAttribute('aria-current')).map((b) => b.textContent)).toEqual(['Editor'])
  expect(screen.getByText('settings.json').parentElement!.textContent).toBe('Saved on this computer in settings.json')
  // A press inside is no press on the backdrop.
  expect(fireEvent.mouseDown(dialog())).toBe(true)
  expect(seen.closed).toBe(0)
  // After the press on the backdrop the browser would move the keyboard to what was pressed: nothing.
  expect(fireEvent.mouseDown(dialog().parentElement!)).toBe(false)
  seen.closed = 0
  ways.forEach((way) => way())
  expect(seen.closed).toBe(3)
})

test('Keyboard shows the list of shortcuts', () => {
  show('keyboard')
  expect(screen.getByText("Shortcuts can't be changed yet.")).toBeTruthy()
  expect(within(screen.getByRole('region', { name: 'Notes' })).getByText('New note').closest('li')!.textContent).toContain('Ctrl+N')
  // Nothing in the list takes the focus, so its scroller does: the arrow keys then work.
  const scroller = screen.getByRole('region', { name: 'All shortcuts' })
  expect(scroller.getAttribute('tabindex')).toBe('0')
  expect(within(scroller).getByRole('region', { name: 'Known gaps' })).toBeTruthy()
  fireEvent.click(nav().getByText('Editor'))
  expect(scroller.hasAttribute('tabindex')).toBe(false)
})

test('what happens to the links when a note is renamed is kept in the vault', async () => {
  vault.rename.on = 'never'
  show('editor')
  const select = screen.getByLabelText('When renaming a note') as unknown as HTMLSelectElement
  await waitFor(() => expect(select.value).toBe('never'))
  expect([...select.options].map((o) => o.textContent)).toEqual(['Ask', 'Always update', 'Never'])
  expect(document.getElementById(select.getAttribute('aria-describedby')!)?.textContent).toBe('Changes [[links]] to it in your other notes. Locked notes stay as they are.')
  fireEvent.change(select, { target: { value: 'always' } })
  await waitFor(() => expect(vault.rename.on).toBe('always'))
  expect(vault.sync.calls.find((c) => c.cmd === 'set_on_rename')!.args).toEqual({ on: 'always' })
  expect(saves()).toEqual([])
  // Not saved: it says so, and shows what is.
  vi.spyOn(api, 'setOnRename').mockRejectedValue('disk full')
  fireEvent.change(select, { target: { value: 'ask' } })
  expect((await screen.findByRole('alert')).textContent).toBe('disk full')
  await waitFor(() => expect(select.value).toBe('always'))
})

test('editor settings apply at once', async () => {
  show('editor')
  const size = field('Font size')
  expect(document.getElementById(size.getAttribute('aria-describedby')!)?.textContent).toBe('From 11 to 20.')
  type('Font size', '2') // on the way to 20
  expect(settings().editor.fontSize).toBe(13)
  type('Font size', '20')
  expect(saves()).toEqual([])
  fireEvent.change(size)
  expect(settings().editor.fontSize).toBe(20)
  fireEvent.blur(size)
  for (const wrong of ['99', '10', '', '12.5']) {
    type('Font size', wrong)
    fireEvent.blur(size)
    expect(size.value, wrong).toBe('20')
  }
  expect(saves()).toEqual([{ editor: { fontSize: 20 } }])

  fireEvent.change(screen.getByLabelText('Line width'), { target: { value: 'narrow' } })
  fireEvent.change(screen.getByLabelText('Tab size'), { target: { value: '4' } })
  for (const label of ['Use spaces', 'Line numbers', 'Check spelling while typing', 'Vim mode']) fireEvent.click(field(label))
  const chosen = { fontSize: 20, lineWidth: 'narrow', tabSize: 4, useSpaces: false, lineNumbers: true, spellCheck: true, vim: true }
  expect(settings().editor).toEqual(chosen)
  await waitFor(() => expect(vault.settings.value.editor).toEqual(chosen))
})

test('the controls show what is set', async () => {
  await updateSettings({ editor: { fontSize: 16, lineWidth: 'full', tabSize: 4, vim: true }, appearance: { accent: 'coral' } })
  show('editor')
  expect(['Font size', 'Line width', 'Tab size'].map((l) => field(l).value)).toEqual(['16', 'full', '4'])
  expect(['Use spaces', 'Line numbers', 'Vim mode'].map((l) => field(l).checked)).toEqual([true, false, true])
  fireEvent.click(nav().getByText('General'))
  expect(field('Coral').checked).toBe(true)
})

test('a font size still being typed counts when the dialog closes', () => {
  const seen = show('editor')
  field('Font size').focus()
  type('Font size', '18')
  fireEvent.mouseDown(dialog().parentElement!)
  expect(seen.closed).toBe(1)
  expect(settings().editor.fontSize).toBe(18)
})

test('the accent changes the page', async () => {
  show('general')
  const accents = within(screen.getByRole('group', { name: 'Accent colour' }))
  expect(accents.getAllByRole('radio')).toHaveLength(4)
  expect(field('Amber').checked).toBe(true)
  fireEvent.click(accents.getByLabelText('Teal'))
  expect(document.documentElement.style.getPropertyValue('--accent')).toBe('#5fc4a6')
  await waitFor(() => expect(vault.settings.value.appearance.accent).toBe('teal'))
})

test('the daily picker sets Blank or a template', () => {
  const { daily } = show('general', () => [template('t1', 'Daily log')])
  const picker = screen.getByLabelText('Daily note template') as HTMLSelectElement
  expect(document.getElementById(picker.getAttribute('aria-describedby')!)?.textContent).toBe("Used by Today's Note. It follows you to your other devices.")
  expect([...picker.options].map((o) => o.textContent)).toEqual(['Blank', 'Daily log'])
  expect(picker.value).toBe('')
  fireEvent.change(picker, { target: { value: 't1' } })
  expect(daily).toHaveBeenCalledWith('t1')
  fireEvent.change(picker, { target: { value: '' } })
  expect(daily).toHaveBeenLastCalledWith(null)
})

test('a daily template that is no longer one is shown as missing', () => {
  const { daily } = show('general', () => [template('t1', 'Daily log')], 'gone')
  const picker = screen.getByLabelText('Daily note template') as HTMLSelectElement
  expect(within(picker).getByRole<HTMLOptionElement>('option', { name: 'Blank (template missing)' }).selected).toBe(true)
  fireEvent.change(picker, { target: { value: '' } })
  expect(daily).toHaveBeenCalledWith(null)
})

test('the daily picker follows a template that goes and comes back', () => {
  const [templates, setTemplates] = createSignal<NoteSummary[]>([])
  show('general', templates, 't1')
  const shown = () => (screen.getByLabelText('Daily note template') as HTMLSelectElement).selectedOptions[0].textContent
  expect(shown()).toBe('Blank (template missing)')
  setTemplates([template('t1', 'Daily log')])
  expect(shown()).toBe('Daily log')
  setTemplates([template('t2', 'Bug')])
  expect(shown()).toBe('Blank (template missing)')
  setTemplates([template('t2', 'Bug'), template('t1', 'Daily log')])
  expect(shown()).toBe('Daily log')
})

test('spelling is off on Linux', () => {
  show('editor')
  expect(field('Check spelling while typing').disabled).toBe(false)
  expect(screen.queryByText('Not available on Linux')).toBeNull()
  cleanup()
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Linux x86_64')
  show('editor')
  expect(field('Check spelling while typing').disabled).toBe(true)
  expect(screen.getByText('Not available on Linux')).toBeTruthy()
})

test('agents: the connection, the switch and both copies', async () => {
  const writeText = vi.fn(async (_: string) => {})
  vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { clipboard: { writeText } }))
  const set = vi.spyOn(api, 'setAgentsSeePersonal').mockResolvedValue()
  show('agents')
  expect(await screen.findByText("Agents can reach Waymark while it's open. When it's closed, they open your notes directly.")).toBeTruthy()
  fireEvent.click(field('Let agents see Personal notes'))
  expect(set).toHaveBeenCalledWith(true)
  expect(screen.getByText('Synced to your devices. Locked notes stay hidden either way.')).toBeTruthy()
  // One that can't be saved goes back, and says why.
  set.mockRejectedValue('no disk')
  fireEvent.click(field('Let agents see Personal notes'))
  expect((await screen.findByRole('alert')).textContent).toBe('no disk')

  fireEvent.click(button('Copy: Connect Claude Code'))
  expect(await screen.findByText('Copied.')).toBeTruthy()
  fireEvent.click(button('Copy: Any MCP client'))
  expect(writeText.mock.calls.map(([text]) => text)).toEqual([
    'claude mcp add waymark -- waymark-mcp',
    '{\n  "mcpServers": {\n    "waymark": {\n      "command": "waymark-mcp"\n    }\n  }\n}',
  ])
  writeText.mockRejectedValue('denied')
  fireEvent.click(button('Copy: Connect Claude Code'))
  expect(await screen.findByText("Couldn't copy: denied")).toBeTruthy()
  cleanup()

  vi.spyOn(api, 'agentStatus').mockResolvedValue({ running: false })
  show('agents')
  expect(await screen.findByText("The agent connection couldn't start. Restart Waymark to try again.")).toBeTruthy()
  expect(screen.queryByText(/Agents can reach Waymark/)).toBeNull()
})

test('about has the version, the licence and three addresses', async () => {
  const writeText = vi.fn(async (_: string) => {})
  vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { clipboard: { writeText } }))
  show('about')
  expect(await screen.findByText('Waymark 0.1.0')).toBeTruthy()
  expect(screen.getByText('Open source · MIT OR Apache-2.0')).toBeTruthy()
  const repo = 'https://github.com/thanhphuchuynh/waymark'
  for (const [name, address] of [['Documentation', `${repo}#readme`], ['Vim guide', `${repo}/blob/main/docs/vim.md`], ['Source code', repo]]) {
    expect(screen.getByText(address)).toBeTruthy()
    fireEvent.click(button(`Copy: ${name}`))
    expect(writeText).toHaveBeenLastCalledWith(address)
  }
})

test('the settings notice shows inside, until dismissed', async () => {
  show('editor')
  expect(screen.queryByRole('alert')).toBeNull()
  vault.settings.refuse = true
  fireEvent.click(field('Line numbers'))
  expect((await screen.findByRole('alert')).textContent).toContain("Couldn't save your settings: disk full. They last until you close Waymark.")
  // In every section: the accent can fail to save too.
  fireEvent.click(nav().getByText('General'))
  expect(screen.getByRole('alert')).toBeTruthy()
  fireEvent.click(button('Dismiss'))
  expect(screen.queryByRole('alert')).toBeNull()
})

test('what came of a press is scrolled to: the end of a long section is out of sight', async () => {
  // jsdom has no scrollIntoView of its own.
  const seen: [string | null, unknown][] = []
  Element.prototype.scrollIntoView = function (how) { seen.push([this.isConnected ? this.textContent : null, how]) }
  try {
    const nearest = { block: 'nearest' }
    const setUp = vi.spyOn(api, 'setUpLock').mockRejectedValue('Use a lock password of at least 8 characters')
    show('general')
    await screen.findByLabelText('Password')
    type('Password', '1234'); type('Verify', '1234')
    await waitFor(() => expect(button('Set').disabled).toBe(false))
    fireEvent.click(button('Set'))
    await waitFor(() => expect(seen).toEqual([['Use a lock password of at least 8 characters', nearest]]))
    // The same answer again, after scrolling away from it.
    await waitFor(() => expect(button('Set').disabled).toBe(false))
    fireEvent.click(button('Set'))
    await waitFor(() => expect(seen).toHaveLength(2))
    expect(setUp).toHaveBeenCalledTimes(2)

    vault.sync.pickedFolder = '/notes-md'
    fireEvent.click(nav().getByText('Export'))
    fireEvent.click(screen.getByText('Export to folder…'))
    await waitFor(() => expect(seen[2]).toEqual(['Exported 3 notes.', nearest]))

    fireEvent.click(nav().getByText('Sync'))
    fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
    await screen.findByLabelText('Server')
    type('Server', 'https://notes.example.com'); type('Username', 'alice'); type('Password', 'nope')
    fireEvent.click(button('Sign In'))
    await waitFor(() => expect(seen[3]).toEqual(['wrong username or password', nearest]))
  } finally { delete (Element.prototype as Partial<Element>).scrollIntoView }
})

test('a sign-in says so until it is done, also while the first sync runs', async () => {
  const every = vi.spyOn(globalThis, 'setInterval')
  const signIn = held<string | null>()
  vi.spyOn(api, 'serverSignIn').mockImplementationOnce(() => signIn.promise)
  show('sync')
  const poll = every.mock.calls.find(([, ms]) => ms === 5000)![0] as () => void
  fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
  await screen.findByLabelText('Server')
  type('Server', 'https://notes.example.com'); type('Username', 'alice'); type('Password', 'correct horse battery')
  fireEvent.click(button('Sign In'))
  expect(button('Signing in…').disabled).toBe(true)
  // The runtime has the server before the call answers.
  vault.sync.status = { ...vault.sync.status, server: 'https://notes.example.com', user: 'alice' }
  poll()
  await wait(20)
  expect(button('Signing in…').disabled).toBe(true)
  signIn.answer(null)
  expect(await screen.findByText('Sync now')).toBeTruthy()
  expect(screen.queryByText('Signing in…')).toBeNull()
})

/** Nothing closes the dialog or leaves the section. */
const stuck = (seen: { closed: number }) => {
  const before = seen.closed
  const title = screen.getByRole('heading', { level: 2 }).textContent
  ways.forEach((way) => way())
  expect(seen.closed).toBe(before)
  for (const b of nav().getAllByRole('button') as HTMLButtonElement[]) {
    expect(b.disabled, b.textContent!).toBe(true)
    fireEvent.click(b)
  }
  expect(screen.getByRole('heading', { level: 2 }).textContent).toBe(title)
}
const free = (seen: { closed: number }) => {
  const before = seen.closed
  ways.forEach((way) => way())
  expect(seen.closed).toBe(before + 3)
  fireEvent.click(nav().getByText('About'))
  expect(screen.getByRole('heading', { level: 2 }).textContent).toBe('About')
}
/** Whether closing the window would ask about a recovery key. */
const asks = () => vault.sync.calls.filter((c) => c.cmd === 'recovery_key_shown').slice(-1)[0]?.args.on
/** The keys the app was told are saved. */
const saved = () => vault.sync.calls.filter((c) => c.cmd === 'recovery_key_saved').map((c) => c.args.key)
/** A call that answers when told to. */
const held = <T,>() => { let answer!: (v: T) => void; let fail!: (e: unknown) => void; const promise = new Promise<T>((a, b) => { answer = a; fail = b }); return { promise, answer, fail } }

test("a key on screen can't be lost: the sync folder's", async () => {
  vault.sync.pickedFolder = '/shared'
  const setup = held<string>()
  vi.spyOn(api, 'syncSetup').mockImplementation(() => setup.promise)
  const seen = show('sync')
  fireEvent.click(await screen.findByText('Choose folder…'))
  await screen.findByLabelText('Passphrase')
  type('Passphrase', 'correct horse'); type('Repeat passphrase', 'correct horse')
  expect(asks()).toBe(false)
  fireEvent.click(button('Create encrypted vault'))
  stuck(seen) // the key is on its way
  // Rust heard of it before it was asked to make the key.
  expect(asks()).toBe(true)
  setup.answer('ABCD-EFGH')
  await screen.findByText('ABCD-EFGH')
  stuck(seen)
  await wait(20) // and what follows it doesn't let go
  stuck(seen)
  expect(screen.getByText('ABCD-EFGH')).toBeTruthy()
  fireEvent.click(screen.getByLabelText(/saved my recovery key/))
  stuck(seen)
  expect(asks()).toBe(true)
  fireEvent.click(button('Done'))
  expect(asks()).toBe(false)
  expect(screen.queryByText('ABCD-EFGH')).toBeNull()
  free(seen)
})

test("a key on screen can't be lost: the server's", async () => {
  const signIn = held<string | null>()
  vi.spyOn(api, 'serverSignIn').mockImplementationOnce(() => signIn.promise)
  const seen = show('sync')
  fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
  await screen.findByLabelText('Server')
  type('Server', 'https://notes.example.com'); type('Username', 'alice'); type('Password', 'correct horse battery')
  type('Setup code', '1234'); type('Confirm password', 'correct horse battery')
  button('Sign In').focus()
  fireEvent.click(button('Sign In'))
  stuck(seen)
  expect(asks()).toBe(true)
  signIn.answer('WXYZ-2345')
  await screen.findByText('WXYZ-2345')
  expect(document.activeElement).toBe(document.body) // a second Return presses nothing
  expect(screen.getByText('alice on https://notes.example.com')).toBeTruthy()
  stuck(seen)
  await wait(20)
  stuck(seen)
  expect(asks()).toBe(true)
  expect(screen.getByText('WXYZ-2345')).toBeTruthy()
  fireEvent.click(button('I’ve saved it'))
  expect(asks()).toBe(false)
  free(seen)
})

test('after a set-up on the server whose answer never came, a sign-in without the code shows its key', async () => {
  const signIn = vi.spyOn(api, 'serverSignIn').mockRejectedValueOnce('no answer. If the account was made all the same, its recovery key comes with your next sign-in.')
  show('sync')
  fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
  await screen.findByLabelText('Server')
  type('Server', 'https://notes.example.com'); type('Username', 'alice'); type('Password', 'correct horse battery')
  type('Setup code', '1234'); type('Confirm password', 'correct horse battery')
  fireEvent.click(button('Sign In'))
  expect((await screen.findByRole('alert')).textContent).toContain('comes with your next sign-in')
  type('Setup code', '')
  signIn.mockResolvedValueOnce('WXYZ-2345')
  fireEvent.click(button('Sign In'))
  await screen.findByText('WXYZ-2345')
  await wait(20)
  expect(asks()).toBe(true)
  expect(saved()).toEqual([])
  fireEvent.click(button('I’ve saved it'))
  expect(asks()).toBe(false)
  expect(saved()).toEqual(['WXYZ-2345'])
})

test('a sign-in or a set-up that fails lets go again', async () => {
  vault.sync.pickedFolder = '/shared'
  const seen = show('sync')
  fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
  await screen.findByLabelText('Server')
  type('Server', 'https://notes.example.com'); type('Username', 'alice'); type('Password', 'nope')
  fireEvent.click(button('Sign In'))
  stuck(seen)
  expect(asks()).toBe(false) // without a setup code no key can come
  await screen.findByRole('alert')
  await waitFor(() => expect(button('Close').disabled).toBe(false))
  fireEvent.click(button('Folder'))
  vi.spyOn(api, 'syncSetup').mockRejectedValue('no space')
  fireEvent.click(screen.getByText('Choose folder…'))
  await screen.findByLabelText('Passphrase')
  type('Passphrase', 'correct horse'); type('Repeat passphrase', 'correct horse')
  fireEvent.click(button('Create encrypted vault'))
  await screen.findByText('no space')
  expect(asks()).toBe(false)
  free(seen)
})

test('Settings stays open while notes are imported', async () => {
  vault.sync.pickedFolder = '/notes'
  const seen = show('import')
  fireEvent.click(screen.getByRole('radio', { name: 'Markdown files' }))
  const reading = held<void>()
  vault.imports.wait = reading.promise
  fireEvent.click(button('Choose Folder…'))
  stuck(seen)
  reading.answer()
  await screen.findByRole('button', { name: 'Import 3 Notes' })
  await waitFor(() => expect(button('Import 3 Notes').disabled).toBe(false))
  fireEvent.click(button('Import 3 Notes'))
  const last = held<unknown>()
  vault.imports.one = () => last.promise
  await screen.findByRole('progressbar')
  await wait(20)
  stuck(seen)
  expect(asks()).toBe(false) // closing the window stops it and writes its log
  last.answer({ kind: 'created', noteId: 'n1', issues: [{ noteTitle: 'Plan', message: 'Image not found: a.png', noteId: 'n1' }] })
  await screen.findByText(/^Imported 3 new notes/)
  await waitFor(() => expect(button('Close').disabled).toBe(false))
  fireEvent.click(screen.getAllByRole('button', { name: 'Open Plan' })[0])
  expect(seen.opened).toHaveBeenCalledWith('n1')
  free(seen)
})

test("a key on screen can't be lost: the lock's", async () => {
  const setUp = held<string | null>()
  vi.spyOn(api, 'setUpLock').mockImplementation(() => setUp.promise)
  const seen = show('general')
  expect(screen.getByRole('heading', { name: 'Locked Notes' })).toBeTruthy()
  await screen.findByLabelText('Password')
  type('Password', 'password1'); type('Verify', 'password1')
  await waitFor(() => expect(button('Set').disabled).toBe(false))
  fireEvent.click(button('Set'))
  stuck(seen)
  expect(asks()).toBe(true)
  lock = { set_up: true, unlocked: true, keys: [] }
  setUp.answer('LOCK-KEY1')
  await screen.findByText('LOCK-KEY1')
  stuck(seen)
  await wait(20)
  stuck(seen)
  expect(asks()).toBe(true)
  expect(screen.getByText('LOCK-KEY1')).toBeTruthy()
  fireEvent.click(button('Done'))
  expect(asks()).toBe(false)
  expect(screen.queryByText('LOCK-KEY1')).toBeNull()
  free(seen)
})

test('what makes no recovery key holds Settings, and the window closes without a question', async () => {
  lock = { set_up: true, unlocked: true, keys: [] }
  const locking = held<void>()
  vi.spyOn(api, 'lockNow').mockImplementation(() => locking.promise)
  const seen = show('general')
  fireEvent.click(await screen.findByText('Lock Now'))
  await waitFor(() => expect(button('Close').disabled).toBe(true))
  expect(asks()).toBe(false)
  locking.answer()
  await waitFor(() => expect(button('Close').disabled).toBe(false))
  free(seen)
})
