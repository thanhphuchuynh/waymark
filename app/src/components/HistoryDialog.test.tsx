// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library'
import { ChangeSet } from '@codemirror/state'
import { createSignal } from 'solid-js'
import { afterEach, beforeEach, expect, test } from 'vitest'
import type { NoteMeta, NoteVersion } from '../api'
import { saves } from '../lib/saves'
import HistoryDialog from './HistoryDialog'

const v = (version: string, more: Partial<NoteVersion> = {}): NoteVersion =>
  ({ version, at: Date.now(), device: 'iMac', agent: null, import: null, added: 1, removed: 0, ...more })
const meta = { id: 'n1', title: 'Plan', updatedAt: 1 } as NoteMeta
let calls: { cmd: string; args: any }[]
let pages: (before: string | null) => NoteVersion[]
let changes = (version: string) => [{ kind: 'same', text: `kept ${version}` }, { kind: 'removed', text: 'gone' }, { kind: 'added', text: 'new' }]
const called = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args)
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))
beforeEach(() => {
  calls = []
  const list = [v('c', { agent: 'Claude Code' }), v('b', { at: Date.now() - 86_400_000, added: 2 }), v('a', { at: null })]
  pages = () => list.map((x) => ({ ...x })) // fresh objects, as over IPC: the rows are rebuilt
  mockIPC((cmd, args: any) => {
    calls.push({ cmd, args })
    if (cmd === 'history') return pages(args.before)
    if (cmd === 'version_text') return `text of ${args.version}`
    if (cmd === 'version_changes') return changes(args.version)
    if (cmd === 'restore_version') return meta
    if (cmd === 'apply_edit') return { meta, version: '2', held: false }
  })
})
afterEach(() => { cleanup(); clearMocks(); saves.reset() })

const show = () => {
  // Behind an object, as in the app: something behind the prop can change while the value doesn't.
  const [state, setState] = createSignal({ rev: 1 })
  const setRevision = (rev: number) => setState({ rev })
  const [note, setNote] = createSignal(meta)
  const seen = { closed: 0, restored: [] as NoteMeta[] }
  render(() => <HistoryDialog note={note()} revision={state().rev} onClose={() => seen.closed++} onRestored={(m) => seen.restored.push(m)} />)
  return { setRevision, setNote, seen }
}
const list = () => within(screen.getByRole('group', { name: 'Versions' }))
const entry = (name: RegExp) => list().findByRole('button', { name })
const restore = () => screen.getByRole('button', { name: 'Restore This Version' }) as HTMLButtonElement
const type = () => saves.edit('n1', ChangeSet.of({ from: 0, insert: 'x' }, 0))

test('lists by day with the agent marked, starting at the newest, which cannot be restored', async () => {
  show()
  const newest = await entry(/Claude Code · agent edit/)
  expect(list().getAllByRole('heading').map((h) => h.textContent)).toEqual(['Today', 'Yesterday', 'Earlier'])
  expect(newest.querySelector('.agent')).toBeTruthy()
  expect((await entry(/created/)).querySelector('.agent')).toBeNull()
  expect(screen.getByText('Plan · 3 versions')).toBeTruthy()
  expect(screen.getByRole('dialog', { name: 'Version History' }).getAttribute('aria-modal')).toBe('true')
  expect(restore().disabled).toBe(true)
  await waitFor(() => expect(screen.getByRole('group', { name: 'Versions' }).contains(document.activeElement)).toBe(true))
})

test('a chosen version shows its changes, or its plain text with the checkbox off', async () => {
  show()
  fireEvent.click(await entry(/\+2 lines/))
  await screen.findByText('kept b')
  expect(screen.getByText('gone').closest('.df')!.className).toContain('d')
  expect(screen.getByText('+1 line added since')).toBeTruthy()
  expect(screen.getByText('−1 removed')).toBeTruthy()
  expect(restore().disabled).toBe(false)
  fireEvent.click(screen.getByLabelText('Highlight changes since this version'))
  await screen.findByText('text of b')
  expect(screen.queryByText('gone')).toBeNull()
})

test('typing is sent before loading and before restoring', async () => {
  type()
  const { seen } = show()
  fireEvent.click(await entry(/\+2 lines/))
  await screen.findByText('kept b')
  expect(calls.map((c) => c.cmd).slice(0, 2)).toEqual(['apply_edit', 'history'])
  calls = []
  type()
  fireEvent.click(restore())
  await waitFor(() => expect(seen.restored).toEqual([meta]))
  expect(calls.map((c) => c.cmd)).toEqual(['apply_edit', 'restore_version'])
  expect(called('restore_version')).toEqual([{ id: 'n1', version: 'b' }])
})

test('a new revision keeps the chosen version, and nothing else reloads', async () => {
  const { setRevision, setNote } = show()
  fireEvent.click(await entry(/\+2 lines/))
  await screen.findByText('kept b')
  setNote({ ...meta })
  setRevision(1)
  await wait(20)
  expect(called('history')).toHaveLength(1)
  ;(await entry(/\+2 lines/)).focus()
  setRevision(2)
  await waitFor(() => expect(called('history')).toHaveLength(2))
  await wait(20)
  expect((await entry(/\+2 lines/)).getAttribute('aria-current')).toBe('true')
  expect(screen.getByText('kept b')).toBeTruthy()
  expect(document.activeElement).toBe(await entry(/\+2 lines/))
})

test('no summary line when nothing changed since the version', async () => {
  const base = changes
  changes = () => [{ kind: 'same', text: 'kept' }]
  show()
  await screen.findByText('kept')
  expect(screen.queryByText(/added since|removed/)).toBeNull()
  changes = base
})

test('the backdrop closes on press; a selection dragged out of the dialog does not', async () => {
  const { seen } = show()
  const dialog = await screen.findByRole('dialog', { name: 'Version History' })
  const backdrop = dialog.parentElement!
  // A drag that ends outside clicks the common ancestor.
  fireEvent.mouseDown(dialog)
  fireEvent.click(backdrop)
  expect(seen.closed).toBe(0)
  expect(fireEvent.mouseDown(backdrop)).toBe(false) // or the keyboard goes to nothing
  expect(seen.closed).toBe(1)
})

test('"Show older versions" asks before the oldest one shown', async () => {
  const first = Array.from({ length: 200 }, (_, i) => v(`p${i}`))
  pages = (before) => (before ? [v('z', { at: null })] : first)
  show()
  fireEvent.click(await screen.findByRole('button', { name: 'Show older versions' }))
  await screen.findByText('Plan · 201 versions')
  expect(called('history').map((a) => a.before)).toEqual([null, 'p199'])
  expect(screen.queryByRole('button', { name: 'Show older versions' })).toBeNull()
})

test('no versions, and Esc or Done closes', async () => {
  pages = () => []
  const { seen } = show()
  await screen.findByText('No versions yet')
  expect(restore().disabled).toBe(true)
  fireEvent.keyDown(window, { key: 'Escape' })
  fireEvent.click(screen.getByRole('button', { name: 'Done' }))
  expect(seen.closed).toBe(2)
})
