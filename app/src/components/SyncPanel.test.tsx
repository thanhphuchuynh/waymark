// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { installFakeVault } from '../test/fakeVault'
import SyncPanel from './SyncPanel'

let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { vault = installFakeVault() })
afterEach(() => { cleanup(); clearMocks() })

test('setting up sync shows the recovery key once and needs confirmation before closing', async () => {
  vault.sync.pickedFolder = '/Users/me/iCloud/Waymark'
  let closed = false
  render(() => <SyncPanel onClose={() => (closed = true)} />)
  fireEvent.click(await screen.findByText('Choose folder…'))
  const pass = await screen.findByLabelText('Passphrase')
  fireEvent.input(pass, { target: { value: 'correct horse' } })
  fireEvent.input(screen.getByLabelText('Repeat passphrase'), { target: { value: 'correct horsE' } })
  fireEvent.click(screen.getByText('Create encrypted vault'))
  expect(await screen.findByText(/don't match/)).toBeTruthy()
  fireEvent.input(screen.getByLabelText('Repeat passphrase'), { target: { value: 'correct horse' } })
  fireEvent.click(screen.getByText('Create encrypted vault'))
  expect(await screen.findByText('ABCD-EFGH-JKMN-PQRS')).toBeTruthy()
  const done = screen.getByText('Done') as HTMLButtonElement
  expect(done.disabled).toBe(true)
  fireEvent.click(screen.getByLabelText(/saved my recovery key/))
  expect(done.disabled).toBe(false)
  fireEvent.click(done)
  expect(closed).toBe(true)
  expect(vault.sync.status.folder).toBe('/Users/me/iCloud/Waymark')
})

test('a folder that already has a vault asks to unlock it, and a wrong passphrase is shown', async () => {
  vault.sync.pickedFolder = '/shared'
  vault.sync.existing = true
  render(() => <SyncPanel onClose={() => {}} />)
  fireEvent.click(await screen.findByText('Choose folder…'))
  fireEvent.input(await screen.findByLabelText('Passphrase or recovery key'), { target: { value: 'nope' } })
  fireEvent.click(screen.getByText('Unlock'))
  expect(await screen.findByRole('alert')).toBeTruthy()
  fireEvent.input(screen.getByLabelText('Passphrase or recovery key'), { target: { value: 'correct horse' } })
  fireEvent.click(screen.getByText('Unlock'))
  await waitFor(() => expect(vault.sync.status.folder).toBe('/shared'))
  expect(await screen.findByText('Sync now')).toBeTruthy()
})

test('exporting to a folder can keep it mirrored, and the mirror can be stopped', async () => {
  vault.sync.pickedFolder = '/Users/me/notes-md'
  render(() => <SyncPanel onClose={() => {}} />)
  fireEvent.click(screen.getByLabelText('Keep this folder updated'))
  fireEvent.click(await screen.findByText('Export to folder…'))
  expect(await screen.findByText(/Exported 3 notes/)).toBeTruthy()
  expect(await screen.findByText('/Users/me/notes-md')).toBeTruthy()
  fireEvent.click(screen.getByText('Stop mirroring'))
  await waitFor(() => expect(screen.queryByText('Stop mirroring')).toBeNull())
})

test('the sync panel lists devices and can forget another one', async () => {
  vault.sync.status = { folder: '/shared', locked: false, lastSync: 1, error: null }
  vault.sync.devices = [
    { id: 'me', name: 'Alices-MacBook', lastSeen: Date.now(), thisDevice: true },
    { id: 'old', name: 'Old-PC', lastSeen: Date.now() - 200 * 864e5, thisDevice: false },
  ]
  vi.spyOn(window, 'confirm').mockReturnValue(true)
  render(() => <SyncPanel onClose={() => {}} />)
  expect(await screen.findByText(/Alices-MacBook/)).toBeTruthy()
  expect(screen.getByText(/\(this computer\)/)).toBeTruthy()
  fireEvent.click(screen.getByLabelText('Forget Old-PC'))
  await waitFor(() => expect(screen.queryByText(/Old-PC/)).toBeNull())
})
