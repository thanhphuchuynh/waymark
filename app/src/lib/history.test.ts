import { expect, test } from 'vitest'
import type { DiffLine, NoteVersion } from '../api'
import { sinceLine, stillChosen, versionDays, versionSize, versionWho } from './history'

const v = (version: string, at: number | null, more: Partial<NoteVersion> = {}): NoteVersion =>
  ({ version, at, device: null, agent: null, import: null, added: 0, removed: 0, ...more })

test('a chosen version that grew is followed', () => {
  const list = [v('c', 300), v('b2', 250), v('a', 100), v('z', null)]
  expect(stillChosen(v('a', 100), list)?.version).toBe('a')
  expect(stillChosen(v('b', 200), list)?.version).toBe('b2')
  expect(stillChosen(v('z', null), list)?.version).toBe('z')
  expect(stillChosen(v('gone', null), list)).toBeUndefined()
  expect(stillChosen(v('gone', 999), list)).toBeUndefined()
  expect(stillChosen(v('a', 100), [])).toBeUndefined()
})

test('who and size', () => {
  expect(versionWho(v('', null, { device: 'iMac' }))).toBe('You on iMac')
  expect(versionWho(v('', null))).toBe('You')
  expect(versionWho(v('', null, { device: '' }))).toBe('You')
  expect(versionWho(v('', null, { device: 'iMac', agent: 'Claude Code' }))).toBe('Claude Code · agent edit')
  expect(versionWho(v('', null, { import: 'applenotes' }))).toBe('Imported from Apple Notes')
  expect(versionWho(v('', null, { import: 'folder' }))).toBe('Imported from Markdown files')
  expect(versionWho(v('', null, { import: 'bear' }))).toBe('Imported from Bear')

  const size = (added: number, removed: number, oldest = false) => versionSize(v('', null, { added, removed }), oldest)
  expect([size(2, 0), size(1, 0)]).toEqual(['+2 lines', '+1 line'])
  expect([size(0, 3), size(0, 1)]).toEqual(['−3 lines', '−1 line'])
  expect(size(2, 3)).toBe('+2 −3 lines')
  expect(size(5, 0, true)).toBe('created')
  expect(size(0, 0)).toBe('no change')

  const line = (kind: DiffLine['kind']) => ({ kind, text: '' })
  expect(sinceLine([line('added'), line('added'), line('same'), line('removed')])).toEqual({ added: '+2 lines added since', removed: '−1 removed' })
})

test('days, with times as recorded: missing, in the future, outside the calendar', () => {
  const now = new Date(2026, 11, 25, 12)
  const ms = (back: number) => now.getTime() - back * 1000
  const all = [v('future', ms(-30 * 86400)), v('today', ms(60)), v('huge', 9223372036854775807),
    v('y', ms(86400)), v('old', ms(10 * 86400)), v('tiny', -9223372036854775808),
    v('none', null), v('skewed', ms(120)), v('first', null)]
  const days = versionDays(all, now, 'en-GB')
  expect(days.map((d) => d[0])).toEqual(['24 Jan 2027', 'Today', 'No date', 'Yesterday', '15 Dec 2026', 'Earlier'])
  expect(days.map((d) => d[1].map((x) => x.version))).toEqual([['future'], ['today', 'skewed'], ['huge', 'tiny', 'none'], ['y'], ['old'], ['first']])
  expect(versionDays([], now)).toEqual([])
})
