// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { ChangeSet } from '@codemirror/state'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { saves } from '../lib/saves'
import LockedNote from './LockedNote'
import Settings, { type Section } from './SettingsPanel'

const SettingsPanel = (p: { start: Section; onClose: () => void }) => <Settings {...p} templates={[]} onOpen={() => {}} dailyTemplate={null} onDailyTemplate={() => {}} />
let calls: { cmd: string; args: any }[]
let status: { set_up: boolean; unlocked: boolean; keys: { key_id: string; hint: string | null; unlocked: boolean; notes: number }[] }
let folder: string | null
const called = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args)
beforeEach(() => {
  calls = []; folder = null; status = { set_up: false, unlocked: false, keys: [] }
  mockIPC((cmd, args: any) => {
    calls.push({ cmd, args })
    if (cmd === 'lock_status') return status
    if (cmd === 'agents_see_personal') return false
    if (cmd === 'sync_status') return { folder, server: null }
    if (cmd === 'lock_blockers') return []
    if (cmd === 'set_up_lock') { status = { set_up: true, unlocked: true, keys: [] }; return args.vaultRecoveryKey ? null : 'ABCD-EFGH' }
    if (cmd === 'unlock') { if (args.password !== 'password1') throw 'Wrong lock password'; return null }
    if (cmd === 'apply_edit') throw 'locked'
    return null
  })
})
afterEach(() => { cleanup(); clearMocks(); saves.reset() })

const type = (label: string, value: string) => fireEvent.input(screen.getByLabelText(label), { target: { value } })
const set = () => screen.getByRole('button', { name: 'Set' }) as HTMLButtonElement

test('set-up needs a matching Verify and shows the new recovery key once', async () => {
  render(() => <SettingsPanel start="general" onClose={() => {}} />)
  await screen.findByLabelText('Password')
  type('Password', 'password1'); type('Verify', 'password2')
  await waitFor(() => expect(calls.some((c) => c.cmd === 'sync_status')).toBe(true))
  expect(set().disabled).toBe(true)
  type('Verify', 'password1')
  await waitFor(() => expect(set().disabled).toBe(false))
  set().focus()
  fireEvent.click(set())
  await screen.findByText('ABCD-EFGH')
  expect(document.activeElement).toBe(document.body) // a second Return doesn't press Done
  expect(called('set_up_lock')).toEqual([{ password: 'password1', hint: null, vaultRecoveryKey: null }])
  fireEvent.click(screen.getByText('Done'))
  await screen.findByText('Lock Now')
  expect(screen.queryByText('ABCD-EFGH')).toBeNull()
})

test('with sync set up, the vault recovery key is asked for', async () => {
  folder = '/sync'
  render(() => <SettingsPanel start="general" onClose={() => {}} />)
  await screen.findByText("I don't have it")
  type('Password', 'password1'); type('Verify', 'password1')
  type('Enter your recovery key so it can also open locked notes', ' KEY ')
  fireEvent.click(set())
  await screen.findByText('Lock Now')
  expect(called('set_up_lock')[0].vaultRecoveryKey).toBe('KEY')
})

test('the toggle lets agents see Personal notes', async () => {
  render(() => <SettingsPanel start="agents" onClose={() => {}} />)
  fireEvent.click(screen.getByLabelText('Let agents see Personal notes'))
  await waitFor(() => expect(called('set_agents_see_personal')).toEqual([{ on: true }]))
})

test('Merge keeps the older key, after warning about the recovery key', async () => {
  status = { set_up: true, unlocked: true, keys: ['old', 'new'].map((key_id) => ({ key_id, hint: null, unlocked: true, notes: 1 })) }
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(true)
  render(() => <SettingsPanel start="general" onClose={() => {}} />)
  fireEvent.click(await screen.findByText('Merge'))
  await waitFor(() => expect(called('merge_lock_keys')).toEqual([{ keep: 'old', gone: 'new' }]))
  expect(confirm.mock.calls[0][0]).toContain('recovery key')
  confirm.mockRestore()
})

test('a locked note unlocks by password, and says when it is wrong', async () => {
  const unlocked = vi.fn()
  render(() => <LockedNote onUnlocked={unlocked} />)
  type('Password', 'nope')
  fireEvent.click(screen.getByText('Unlock'))
  await screen.findByText('Wrong lock password')
  expect(unlocked).not.toHaveBeenCalled()
  type('Password', 'password1')
  fireEvent.click(screen.getByText('Unlock'))
  await waitFor(() => expect(unlocked).toHaveBeenCalled())
  expect(called('unlock').slice(-1)[0]).toEqual({ password: 'password1' })
})

test('held typing is sent before locking, and a failure to send it is reported', async () => {
  saves.edit('n1', ChangeSet.of({ from: 0, insert: 'secret' }, 0))
  await saves.lockNow()
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit', 'lock_now'])
  saves.edit('n1', ChangeSet.of({ from: 0, insert: 'x' }, 0))
  expect(await saves.flushAllReporting()).toBe('locked')
})
