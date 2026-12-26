// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { createSignal, Show } from 'solid-js'
import { afterEach, beforeEach, expect, test } from 'vitest'
import { saves } from '../lib/saves'
import { RELOAD_EVENT } from './EditorPane'
import LinksSection from './LinksSection'

const card = (id: string, title: string, hit: string) => ({ id, title, notebookId: 'b1', updatedAt: Date.now(), before: 'see ', hit, after: ' here' })
let calls: { cmd: string; args: any }[]
let back: Record<string, any[]>
let mentions: Record<string, any[]>
let reply: (cmd: string, args: any) => unknown
const called = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args)
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))
beforeEach(() => {
  calls = []; back = { n1: [card('a', 'Alpha', 'Design')] }; mentions = { n1: [card('m', 'Mid', 'design')] }
  reply = (cmd, a) => {
    if (cmd === 'backlinks') return back[a.id] ?? []
    if (cmd === 'unlinked_mentions') return mentions[a.id] ?? []
    if (cmd === 'link_mention') { mentions.n1 = []; back.n1 = [...back.n1, card('m', 'Mid', 'Design')]; return true }
  }
  mockIPC((cmd, args: any) => { calls.push({ cmd, args }); return reply(cmd, args) })
})
afterEach(() => { cleanup(); clearMocks(); saves.reset() })

const show = () => {
  const [id, setId] = createSignal('n1')
  const [title, setTitle] = createSignal('Design')
  const [revision, setRevision] = createSignal(0)
  const opened: string[] = []
  const errors: unknown[] = []
  render(() => <LinksSection id={id()} title={title()} revision={revision()} books={[{ id: 'b1', label: 'Work' }]} onOpen={(i) => opened.push(i)} onError={(e) => errors.push(e)} />)
  return { setId, setTitle, setRevision, opened, errors }
}

test('shows backlinks and mentions with the hit marked, and a card opens its note', async () => {
  const { opened } = show()
  await screen.findByText('Linked from 1 note')
  await screen.findByText('Mentioned without a link · 1')
  expect([...document.querySelectorAll('mark')].map((m) => m.textContent)).toEqual(['Design', 'design'])
  fireEvent.click(screen.getByRole('button', { name: /Alpha/ }))
  expect(opened).toEqual(['a'])
})

test('says that there are more mentions than are listed', async () => {
  mentions = { n1: Array.from({ length: 200 }, (_, i) => card(`m${i}`, `Mid ${i}`, 'design')) }
  show()
  await screen.findByText('Mentioned without a link · 200+')
})

test('says when no note links here', async () => {
  back = {}; mentions = {}
  show()
  await screen.findByText('No notes link here yet')
})

test('backlinks show without waiting for the mentions', async () => {
  const base = reply
  reply = (cmd, a) => (cmd === 'unlinked_mentions' ? new Promise(() => {}) : base(cmd, a))
  show()
  await screen.findByText('Linked from 1 note')
})

test('Link takes the row out at once, links, reloads that note and loads again', async () => {
  let linked!: () => void
  const base = reply
  reply = (cmd, a) => (cmd === 'link_mention' ? new Promise<void>((r) => { linked = r }).then(() => base(cmd, a)) : base(cmd, a))
  const reloaded: string[] = []
  const on = (e: Event) => reloaded.push((e as CustomEvent).detail.id)
  window.addEventListener(RELOAD_EVENT, on)
  const { setRevision } = show()
  fireEvent.click(await screen.findByRole('button', { name: 'Link the mention in Mid' }))
  expect(screen.queryByRole('button', { name: 'Link the mention in Mid' })).toBeNull()
  setRevision(1) // a load before the link is done must not bring the row back
  await wait(350)
  expect(screen.queryByRole('button', { name: 'Link the mention in Mid' })).toBeNull()
  linked()
  await screen.findByText('Linked from 2 notes')
  expect(called('link_mention')).toEqual([{ src: 'm', target: 'n1' }])
  expect(reloaded).toEqual(['m'])
  window.removeEventListener(RELOAD_EVENT, on)
})

test('a Link that fails brings the row back and reports it', async () => {
  const base = reply
  reply = (cmd, a) => { if (cmd === 'link_mention') throw 'nope'; return base(cmd, a) }
  const { errors } = show()
  fireEvent.click(await screen.findByRole('button', { name: 'Link the mention in Mid' }))
  await waitFor(() => expect(errors).toEqual(['nope']))
  await screen.findByRole('button', { name: 'Link the mention in Mid' })
})

test('a failed load keeps the old list and reports it', async () => {
  const { setRevision, errors } = show()
  await screen.findByText('Mentioned without a link · 1')
  reply = () => { throw 'broken' }
  setRevision(1)
  await waitFor(() => expect(errors).toEqual(['broken', 'broken']))
  expect(screen.getByText('Linked from 1 note')).toBeTruthy()
  expect(screen.getByText('Mentioned without a link · 1')).toBeTruthy()
  expect(screen.queryByText('No notes link here yet')).toBeNull()
})

test('asks once after going through several notes, and not for unchanged values', async () => {
  const { setId, setRevision, setTitle } = show()
  setId('n2'); setId('n3')
  await screen.findByText('No notes link here yet')
  expect(called('backlinks')).toEqual([{ id: 'n3' }])
  setRevision(0); setTitle('Design')
  await wait(350)
  expect(called('unlinked_mentions')).toEqual([{ id: 'n3' }])
  setTitle('Other')
  await waitFor(() => expect(called('unlinked_mentions')).toHaveLength(2))
})

test('an answer for the previous note is dropped', async () => {
  let late!: (v: unknown) => void
  const base = reply
  reply = (cmd, a) => (cmd === 'backlinks' && a.id === 'n1' ? new Promise((r) => { late = r }) : base(cmd, a))
  const { setId } = show()
  await waitFor(() => expect(late).toBeTruthy())
  setId('n2')
  await screen.findByText('No notes link here yet')
  late([card('a', 'Alpha', 'Design')])
  await wait(20)
  expect(screen.queryByText('Alpha')).toBeNull()
  expect(called('unlinked_mentions')).toEqual([{ id: 'n2' }])
})

test('more than 20 are behind "Show all"', async () => {
  back.n1 = Array.from({ length: 21 }, (_, i) => card(`c${i}`, `Note ${i}`, 'Design'))
  show()
  fireEvent.click(await screen.findByRole('button', { name: 'Show all 21' }))
  expect(screen.getByText('Note 20')).toBeTruthy()
})

const linkHeld = () => {
  const held = { done: () => {} }
  const base = reply
  reply = (cmd, a) => (cmd === 'link_mention' ? new Promise<void>((r) => { held.done = r }).then(() => base(cmd, a)) : base(cmd, a))
  return held
}

test('nothing is asked for, or thrown, after the section is gone during a Link', async () => {
  const held = linkHeld()
  const [open, setOpen] = createSignal<{ id: string } | undefined>({ id: 'n1' })
  render(() => <Show when={open()}>{(m) => <LinksSection id={m().id} title="Design" revision={0} books={[]} onOpen={() => {}} onError={() => {}} />}</Show>)
  fireEvent.click(await screen.findByRole('button', { name: 'Link the mention in Mid' }))
  await wait(10)
  setOpen(undefined)
  const before = calls.length
  held.done()
  await wait(20)
  expect(calls.slice(before)).toEqual([])
})

test('linking the only mention does not say that no note links here', async () => {
  back = {}
  const held = linkHeld()
  show()
  fireEvent.click(await screen.findByRole('button', { name: 'Link the mention in Mid' }))
  await wait(10)
  expect(screen.queryByText('No notes link here yet')).toBeNull()
  back.n1 = []
  held.done()
  await screen.findByText('Linked from 1 note')
})

test('cards of locked notes go at once, even when loading again fails', async () => {
  const [locked, setLocked] = createSignal<ReadonlySet<string>>(new Set())
  const [revision, setRevision] = createSignal(0)
  render(() => <LinksSection id="n1" title="Design" revision={revision()} locked={locked()} books={[]} onOpen={() => {}} onError={() => {}} />)
  await screen.findByText('Mentioned without a link · 1')
  reply = () => { throw 'broken' }
  setLocked(new Set(['a', 'm']))
  setRevision(1)
  expect(screen.queryByText('Alpha')).toBeNull()
  expect(screen.queryByText('Mid')).toBeNull()
  await wait(300)
  expect(screen.queryByText('Alpha')).toBeNull()
})
