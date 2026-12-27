// @vitest-environment jsdom
import { clearMocks } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { installFakeVault } from '../test/fakeVault'
import Settings, { type Section } from './SettingsPanel'

const SettingsPanel = (p: { start: Section; onClose: () => void }) => <Settings {...p} onOpen={() => {}} templates={[]} dailyTemplate={null} onDailyTemplate={() => {}} />
let vault: ReturnType<typeof installFakeVault>
beforeEach(() => { vault = installFakeVault() })
afterEach(() => { cleanup(); clearMocks() })

test('setting up sync shows the recovery key once and needs confirmation before closing', async () => {
  vault.sync.pickedFolder = '/Users/me/iCloud/Waymark'
  let closed = false
  render(() => <SettingsPanel start="sync" onClose={() => (closed = true)} />)
  fireEvent.click(await screen.findByText('Choose folder…'))
  const pass = await screen.findByLabelText('Passphrase')
  fireEvent.input(pass, { target: { value: 'correct horse' } })
  fireEvent.input(screen.getByLabelText('Repeat passphrase'), { target: { value: 'correct horsE' } })
  fireEvent.click(screen.getByText('Create encrypted vault'))
  expect(await screen.findByText(/don't match/)).toBeTruthy()
  fireEvent.input(screen.getByLabelText('Repeat passphrase'), { target: { value: 'correct horse' } })
  fireEvent.click(screen.getByText('Create encrypted vault'))
  // Closing while the key is on its way would lose it.
  fireEvent.click(screen.getByLabelText('Close'))
  fireEvent.mouseDown(screen.getByRole('dialog').parentElement!)
  expect(closed).toBe(false)
  expect(await screen.findByText('ABCD-EFGH-JKMN-PQRS')).toBeTruthy()
  const done = screen.getByText('Done') as HTMLButtonElement
  expect(done.disabled).toBe(true)
  fireEvent.click(screen.getByLabelText(/saved my recovery key/))
  expect(done.disabled).toBe(false)
  fireEvent.click(done)
  // Back to the status, which has the folder.
  expect(await screen.findByText('Sync now')).toBeTruthy()
  expect(screen.getByText('/Users/me/iCloud/Waymark')).toBeTruthy()
  expect(screen.queryByText('ABCD-EFGH-JKMN-PQRS')).toBeNull()
  expect(closed).toBe(false)
  fireEvent.click(screen.getByLabelText('Close'))
  expect(closed).toBe(true)
  expect(vault.sync.status.folder).toBe('/Users/me/iCloud/Waymark')
})

test('a folder that already has a vault asks to unlock it, and a wrong passphrase is shown', async () => {
  vault.sync.pickedFolder = '/shared'
  vault.sync.existing = true
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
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
  render(() => <SettingsPanel start="export" onClose={() => {}} />)
  fireEvent.click(screen.getByLabelText('Keep this folder updated'))
  fireEvent.click(await screen.findByText('Export to folder…'))
  expect(await screen.findByText(/Exported 3 notes/)).toBeTruthy()
  expect(await screen.findByText('/Users/me/notes-md')).toBeTruthy()
  fireEvent.click(screen.getByText('Stop mirroring'))
  await waitFor(() => expect(screen.queryByText('Stop mirroring')).toBeNull())
})

test('the sync panel lists devices and can forget another one', async () => {
  vault.sync.status = { server: null, user: null, folder: '/shared', locked: false, lastSync: 1, error: null }
  vault.sync.devices = [
    { id: 'me', name: 'Alices-MacBook', lastSeen: Date.now(), thisDevice: true },
    { id: 'old', name: 'Old-PC', lastSeen: Date.now() - 200 * 864e5, thisDevice: false },
  ]
  vi.spyOn(window, 'confirm').mockReturnValue(true)
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  expect(await screen.findByText(/Alices-MacBook/)).toBeTruthy()
  expect(screen.getByText(/\(this computer\)/)).toBeTruthy()
  fireEvent.click(screen.getByLabelText('Forget Old-PC'))
  await waitFor(() => expect(screen.queryByText(/Old-PC/)).toBeNull())
})

const type = (label: string | RegExp, value: string) => fireEvent.input(screen.getByLabelText(label), { target: { value } })
const calls = (cmd: string) => vault.sync.calls.filter((c) => c.cmd === cmd)
const signInForm = async () => {
  fireEvent.click(await screen.findByRole('button', { name: 'Waymark server' }))
  fireEvent.input(await screen.findByLabelText('Server'), { target: { value: 'https://notes.example.com' } })
  type('Username', 'alice')
}
const signedIn = () => { vault.sync.status = { ...vault.sync.status, server: 'https://notes.example.com', user: 'alice', lastSync: Date.now() } }

test('cancelling the confirmation keeps the folder device', async () => {
  vault.sync.status = { ...vault.sync.status, folder: '/shared' }
  vault.sync.devices = [{ id: 'old', name: 'Old-PC', lastSeen: Date.now(), thisDevice: false }]
  // The dialog plugin's confirm() is async in the real app.
  vi.spyOn(window, 'confirm').mockResolvedValue(false as never)
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  fireEvent.click(await screen.findByLabelText('Forget Old-PC'))
  await new Promise((r) => setTimeout(r, 20))
  expect(calls('sync_forget_device')).toHaveLength(0)
})

test('a device that is gone with unread files leaves the list, and the panel says so', async () => {
  vault.sync.status = { ...vault.sync.status, folder: '/shared' }
  vault.sync.devices = [{ id: 'old', name: 'Old-PC', lastSeen: Date.now(), thisDevice: false }]
  vault.sync.forgetError = 'The device is removed. 1 of its file(s) could not be read'
  vi.spyOn(window, 'confirm').mockResolvedValue(true as never)
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  fireEvent.click(await screen.findByLabelText('Forget Old-PC'))
  expect((await screen.findByRole('alert')).textContent).toBe(vault.sync.forgetError)
  await waitFor(() => expect(screen.queryByText(/Old-PC/)).toBeNull())
})

test('signing_in_to_a_server_with_a_setup_code_shows_the_recovery_key_once', async () => {
  let closed = false
  render(() => <SettingsPanel start="sync" onClose={() => (closed = true)} />)
  await signInForm()
  type('Password', 'correct horse battery')
  type('Setup code', 'code-1')
  type('Confirm password', 'correct horse batterY')
  expect(screen.getByText("Passwords don't match")).toBeTruthy()
  expect((screen.getByText('Sign In') as HTMLButtonElement).disabled).toBe(true)
  type('Confirm password', 'correct horse battery')
  fireEvent.click(screen.getByText('Sign In'))
  // Closing now would lose the key.
  fireEvent.click(screen.getByLabelText('Close'))
  expect(closed).toBe(false)
  expect(await screen.findByText('WXYZ-2345-6789-ABCD')).toBeTruthy()
  expect(screen.getByText("Save this recovery key. Waymark can't show it again.")).toBeTruthy()
  expect(screen.getByText('Copy')).toBeTruthy()
  expect((screen.getByLabelText('Close') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.mouseDown(screen.getByRole('dialog').parentElement!)
  expect(closed).toBe(false)
  fireEvent.click(screen.getByText('I’ve saved it'))
  expect(await screen.findByText('Synced just now · changes arrive instantly')).toBeTruthy()
  expect(screen.queryByText('WXYZ-2345-6789-ABCD')).toBeNull()
  expect(calls('server_sign_in')[0].args).toMatchObject({ setupCode: 'code-1', user: 'alice' })
})

test('a_short_password_is_refused_before_calling_the_server', async () => {
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  await signInForm()
  type('Password', 'short')
  type('Setup code', 'code-1')
  type('Confirm password', 'short')
  fireEvent.click(screen.getByText('Sign In'))
  fireEvent.keyDown(screen.getByLabelText('Password'), { key: 'Enter' })
  expect((screen.getByText('Sign In') as HTMLButtonElement).disabled).toBe(true)
  expect(calls('server_sign_in')).toHaveLength(0)
})

test('server_devices_can_be_signed_out', async () => {
  signedIn()
  vault.sync.devices = [
    { id: 'me', name: 'Alices-MacBook', lastSeen: Date.now(), thisDevice: true },
    { id: 'old', name: 'Old-PC', lastSeen: Date.now(), thisDevice: false },
  ]
  // The dialog plugin's confirm() is async in the real app.
  const confirm = vi.spyOn(window, 'confirm').mockResolvedValue(false as never)
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  fireEvent.click(await screen.findByLabelText('Sign out Old-PC'))
  await new Promise((r) => setTimeout(r, 20))
  expect(calls('server_revoke_device')).toHaveLength(0)
  confirm.mockResolvedValue(true as never)
  fireEvent.click(screen.getByLabelText('Sign out Old-PC'))
  await waitFor(() => expect(screen.queryByText(/Old-PC/)).toBeNull())
})

test('a wrong password is shown, and a folder vault is offered to move', async () => {
  vault.sync.status = { ...vault.sync.status, folder: '/shared' }
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  await signInForm()
  type('Password', 'nope')
  fireEvent.click(screen.getByText('Sign In and Move Vault'))
  expect((await screen.findByRole('alert')).textContent).toBe('wrong username or password')
})

test('a revoked device is asked to sign in again, and the password is cleared after signing in', async () => {
  signedIn()
  vault.sync.status = { ...vault.sync.status, error: 'signed out of the server' }
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  expect(await screen.findByText('Signed out — sign in again')).toBeTruthy()
  type('Password', 'correct horse battery')
  fireEvent.click(screen.getByText('Sign In'))
  expect(await screen.findByText('Sync now')).toBeTruthy()
  expect(screen.queryByLabelText('Password')).toBeNull()
})

test('the password can be changed, and reset with the recovery key', async () => {
  signedIn()
  render(() => <SettingsPanel start="sync" onClose={() => {}} />)
  fireEvent.click(await screen.findByText('Change password'))
  type('Current password', 'correct horse battery')
  type('New password (at least 12 characters)', 'another long password')
  type('Confirm new password', 'another long password')
  fireEvent.click(screen.getByLabelText('Sign out my other devices'))
  fireEvent.click(screen.getByText('Change'))
  expect(await screen.findByText('Password changed. Use the new one from now on.')).toBeTruthy()
  expect(calls('server_change_password')[0].args).toMatchObject({ signOutOthers: true })
  expect((screen.getByLabelText('Current password') as HTMLInputElement).value).toBe('')

  fireEvent.click(screen.getByText('Forgot password?'))
  type('Recovery key', 'WXYZ-2345-6789-ABCD')
  type('New password (at least 12 characters)', 'yet another password')
  type('Confirm new password', 'yet another password')
  fireEvent.click(screen.getByText('Set Password'))
  await waitFor(() => expect(screen.queryByLabelText('Recovery key')).toBeNull())
  expect(calls('server_reset_password')[0].args).toMatchObject({ user: 'alice', code: null })
})
