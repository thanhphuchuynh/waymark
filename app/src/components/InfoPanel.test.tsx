// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen, waitFor } from '@solidjs/testing-library'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import type { NoteMeta } from '../api'
import InfoPanel from './InfoPanel'

const meta = (over: Partial<NoteMeta> = {}): NoteMeta =>
  ({ id: 'n1', title: 'ETS', notebookId: null, tags: [], status: null, pinned: false, trashed: false, createdAt: 0, updatedAt: 0, ...over })
let calls: [string, any][]
let refuse = ''
beforeEach(() => {
  calls = []
  refuse = ''
  mockIPC((cmd, a: any) => { calls.push([cmd, a]); if (refuse) throw refuse; return meta({ template: a.on }) })
})
afterEach(() => { cleanup(); clearMocks() })

const info = (m: NoteMeta, onSaved: (m: NoteMeta) => void = () => {}, onError: (e: unknown) => void = () => {}) =>
  render(() => <InfoPanel meta={m} body="" books={[]} onSaved={onSaved} onError={onError} onRemind={() => {}} />)

test('Make Template marks the note', async () => {
  const onSaved = vi.fn()
  info(meta(), onSaved)
  fireEvent.click(screen.getByText('Make Template'))
  await waitFor(() => expect(onSaved).toHaveBeenCalledWith(meta({ template: true })))
  expect(calls).toEqual([['set_template', { id: 'n1', on: true }]])
})

test('Stop Using as Template takes the mark off', async () => {
  info(meta({ template: true }))
  fireEvent.click(screen.getByText('Stop Using as Template'))
  await waitFor(() => expect(calls).toEqual([['set_template', { id: 'n1', on: false }]]))
})

test("the core's refusal is shown as it is", async () => {
  refuse = "A locked note can't be a template"
  const onError = vi.fn()
  info(meta(), () => {}, onError)
  fireEvent.click(screen.getByText('Make Template'))
  await waitFor(() => expect(onError).toHaveBeenCalledWith("A locked note can't be a template"))
})

test('a template has no Remind Me, Due date or Lock Note', () => {
  info(meta({ template: true }))
  expect(screen.queryByText('Remind Me…')).toBeNull()
  expect(screen.queryByLabelText('Due date')).toBeNull()
  expect(screen.queryByText('Lock Note')).toBeNull()
})

test('a locked note and a trashed one have no Make Template', () => {
  info(meta({ locked: true }))
  expect(screen.getByText('Remove Lock')).toBeTruthy()
  expect(screen.queryByText('Make Template')).toBeNull()
  cleanup()
  info(meta({ trashed: true }))
  expect(screen.queryByText('Make Template')).toBeNull()
})
