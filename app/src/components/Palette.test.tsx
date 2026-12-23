// @vitest-environment jsdom
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { cleanup, fireEvent, render, screen } from '@solidjs/testing-library'
import { afterEach, expect, test } from 'vitest'
import Palette from './Palette'

afterEach(() => { cleanup(); clearMocks() })

test('a hit found in an image or recording says so under its title', async () => {
  const hit = (id: string, foundIn: 'image' | 'recording' | null) =>
    ({ meta: { id, title: id }, snippet: `snippet of ${id}`, foundIn })
  mockIPC((cmd) => (cmd === 'search' ? [hit('Receipt', 'image'), hit('Standup', 'recording'), hit('Plan', null)] : undefined))
  render(() => <Palette commands={[]} onOpen={() => {}} onClose={() => {}} />)
  fireEvent.input(screen.getByLabelText('Search notes and commands'), { target: { value: 'x' } })
  const rows = await screen.findAllByRole('option')
  expect(rows[0].textContent).toBe('ReceiptFound in imagesnippet of Receipt')
  expect(rows[1].textContent).toBe('StandupFound in recordingsnippet of Standup')
  expect(rows[2].textContent).toBe('Plansnippet of Plan')
})
