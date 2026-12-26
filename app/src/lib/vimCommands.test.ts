// @vitest-environment jsdom
import { EditorView } from '@codemirror/view'
import { getCM, Vim, vim } from '@replit/codemirror-vim'
import { expect, test } from 'vitest'
import { VIM_EVENT, type VimCommand } from './vimCommands'
import { VIM_HELP } from './vimHelp'

const editor = (doc = '') => {
  const view = new EditorView({ doc, extensions: vim(), parent: document.body })
  return { view, cm: getCM(view)! }
}

test('every command in the help exists', () => {
  const { view, cm } = editor()
  const sent: { command: VimCommand; arg: string }[] = []
  document.body.addEventListener(VIM_EVENT, (e) => sent.push((e as CustomEvent).detail))
  const rows = VIM_HELP.find((g) => g.title === 'Waymark commands')!.rows
  for (const [keys] of rows) Vim.handleEx(cm as never, keys.slice(1).replace('<title>', 'Two words'))
  expect(rows.map(([keys], i) => [keys, sent[i]?.command, sent[i]?.arg])).toEqual([
    [':w', 'save', ''], [':q', 'close', ''], [':wq', 'saveClose', ''], [':x', 'saveClose', ''],
    [':sp', 'split', ''], [':vs', 'split', ''], [':e <title>', 'open', 'Two words'],
  ])
  Vim.handleEx(cm as never, 'e!') // Vim's reload: no title
  expect(sent[sent.length - 1]).toEqual({ command: 'open', arg: '' })
  view.destroy()
})

test(':s/a/b/ and :sort still work', () => {
  const { view, cm } = editor('cab\nbab')
  Vim.handleEx(cm as never, '%s/a/x/')
  expect(view.state.doc.toString()).toBe('cxb\nbxb')
  Vim.handleEx(cm as never, 'sort')
  expect(view.state.doc.toString()).toBe('bxb\ncxb')
  view.destroy()
})
