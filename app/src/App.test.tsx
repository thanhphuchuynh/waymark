// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { afterEach, beforeAll, beforeEach, expect, test } from 'vitest'
import App from './App'
import { installFakeVault } from './test/fakeVault'

beforeAll(() => {
  // CodeMirror measures layout; jsdom has no layout engine.
  const rect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0, toJSON() {} }) as DOMRect
  Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList
  Range.prototype.getBoundingClientRect = rect
})
let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { localStorage.clear(); vault = installFakeVault() })
afterEach(() => { cleanup(); clearMocks() })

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
