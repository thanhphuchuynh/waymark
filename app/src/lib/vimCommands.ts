// Waymark's commands for Vim's `:` line. Vim keeps one list of them for all editors, so importing this defines them.
import { Vim } from '@replit/codemirror-vim'

export type VimCommand = 'save' | 'close' | 'saveClose' | 'split' | 'open'
/** Sent from the editor the command was typed in, so that its pane can answer. */
export const VIM_EVENT = 'waymark:vim'

const COMMANDS: [name: string, short: string, command: VimCommand][] = [
  ['write', 'w', 'save'], ['quit', 'q', 'close'], ['wq', 'wq', 'saveClose'], ['xit', 'x', 'saveClose'],
  ['split', 'sp', 'split'], ['vsplit', 'vs', 'split'], ['edit', 'e', 'open'],
]
for (const [name, short, command] of COMMANDS) Vim.defineEx(name, short, (cm: any, params: { argString?: string }) => {
  // `:e!` reloads in Vim: the `!` is not part of a title.
  const arg = (params.argString ?? '').replace(/^!/, '').trim()
  cm.cm6.dom.dispatchEvent(new CustomEvent(VIM_EVENT, { bubbles: true, detail: { command, arg } }))
})
