import { Show } from 'solid-js'
import type { RenameBarState } from '../lib/rename'
import { Btn } from './ServerSync'

/** Between a note's title and its text: the links to a note that was renamed (lib/rename). */
export default function RenameBar(props: { bar: RenameBarState; line: string; onUpdate: () => void; onNotNow: () => void; onUndo: () => void }) {
  const busy = () => props.bar.phase === 'updating'
  // A click leaves the keyboard where it is, in the text mostly, and that pane the one that is worked in.
  return (
    <div role="status" class="template-banner rename-bar" onMouseDown={(e) => { e.preventDefault(); e.stopPropagation() }}>
      <span style={{ flex: 1, 'min-width': '180px' }}>{props.line}</span>
      <Show when={props.bar.phase !== 'done'} fallback={<Btn onClick={props.onUndo}>Undo</Btn>}>
        <Btn primary disabled={busy()} onClick={props.onUpdate}>Update Links</Btn>
        <Btn disabled={busy()} onClick={props.onNotNow}>Not Now</Btn>
      </Show>
    </div>
  )
}
