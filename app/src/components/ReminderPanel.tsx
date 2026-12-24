import { createSignal, For, onMount, Show } from 'solid-js'
import { api, type NoteMeta, type NoteSummary, type Repeat } from '../api'
import { chipTone, deviceZone, dueLabel, dueTone, instantOf, localTime, quickChoices, reminderLabel, repeatLabel, type Tone } from '../lib/reminders'

const TONES: Record<Tone, string> = { plain: 'var(--muted)', today: 'var(--accent)', overdue: 'var(--coral)' }

/** A note's reminder and due date as chips. The × and click handlers are left out where read-only. */
export function Chips(props: { note: NoteSummary; onEdit?: () => void; onRemove?: () => void }) {
  // In the Trash there is no view: a reminder that sync merged in still shows.
  const reminder = () => (props.note.reminder || props.note.meta.trashed ? props.note.meta.reminder : null)
  const chip = (tone: Tone) => ({ color: TONES[tone], display: 'inline-flex', gap: '4px', 'align-items': 'center' })
  return (
    <>
      <Show when={reminder()}>{(r) => {
        const label = () => <><span aria-hidden="true">⏰</span> {reminderLabel(r(), props.note.reminder, new Date())}</>
        return (
          <span class="pill" style={chip(props.note.reminder ? chipTone(props.note.reminder) : 'plain')}>
            <Show when={props.onEdit} fallback={<span>{label()}</span>}><button style={{ color: 'inherit', 'font-size': 'inherit', 'text-align': 'left' }} onClick={() => props.onEdit!()}>{label()}</button></Show>
            <Show when={props.onRemove}><button style={{ color: 'inherit' }} aria-label="Remove reminder" onClick={() => props.onRemove!()}>×</button></Show>
          </span>
        )
      }}</Show>
      <Show when={props.note.meta.due}>{(due) => (
        <span class="pill" style={chip(dueTone(props.note))}><span aria-hidden="true">📅</span> {dueLabel(due())}</span>
      )}</Show>
    </>
  )
}

/** Set, edit or remove a note's one reminder. `onClose` gets the note's new meta after a change. */
export default function ReminderPanel(props: { note: NoteMeta; onClose: (saved?: NoteMeta) => void }) {
  const old = props.note.reminder
  // The field is in device time; a reminder from another zone is converted.
  const [at, setAt] = createSignal(old ? (old.zone === deviceZone() ? old.at : localTime(new Date(instantOf(old.at, old.zone)))) : localTime(quickChoices(new Date())[1].date))
  const [repeat, setRepeat] = createSignal<Repeat>(old?.repeat ?? 'none')
  const [message, setMessage] = createSignal(old?.message ?? '')
  const [error, setError] = createSignal('')
  let field!: HTMLInputElement
  onMount(() => field.focus())
  const save = (p: Promise<NoteMeta>) => p.then(props.onClose).catch((e) => setError(String(e)))
  const submit = (e: Event) => {
    e.preventDefault()
    if (at()) save(api.setReminder(props.note.id, at(), deviceZone(), repeat(), message().trim() || null))
  }
  const row = { display: 'flex', 'align-items': 'center', gap: '8px' }

  return (
    <div onClick={() => props.onClose()} onKeyDown={(e) => { if (e.key === 'Escape') props.onClose() }}
      style={{ position: 'fixed', inset: 0, background: 'rgba(5,6,8,0.55)', display: 'flex', 'justify-content': 'center', 'align-items': 'flex-start', 'padding-top': '12vh', 'z-index': 10 }}>
      <form role="dialog" aria-label="Remind Me" onClick={(e) => e.stopPropagation()} onSubmit={submit}
        style={{ width: 'min(380px, 90vw)', 'max-height': '76vh', overflow: 'auto', display: 'flex', 'flex-direction': 'column', gap: '10px', padding: '16px', background: 'var(--bg)', border: '1px solid var(--line-strong)', 'border-radius': '12px', 'box-shadow': '0 24px 64px rgba(0,0,0,0.5)' }}>
        <div style={{ display: 'flex', 'flex-direction': 'column' }}>
          <For each={quickChoices(new Date())}>{(c) => (
            <button type="button" class="row" style={{ 'justify-content': 'space-between' }} onClick={() => setAt(localTime(c.date))}>
              <span>{c.label}</span>
              <span class="label" aria-hidden="true">{c.date.toLocaleString(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' })}</span>
            </button>
          )}</For>
        </div>
        <label style={row}><span style={{ width: '64px' }}>Date</span>
          <input ref={field} type="datetime-local" class="field" style={{ flex: 1 }} required value={at()} onInput={(e) => setAt(e.currentTarget.value)} /></label>
        <label style={row}><span style={{ width: '64px' }}>Repeat</span>
          <select class="field" style={{ flex: 1 }} value={repeat()} onChange={(e) => setRepeat(e.currentTarget.value as Repeat)}>
            <For each={['none', 'daily', 'weekdays', 'weekly', 'monthly', 'yearly'] as const}>{(r) => (
              <option value={r} selected={r === repeat()}>{repeatLabel(r)?.replace(/^e/, 'E') ?? 'Never'}</option>
            )}</For>
          </select></label>
        <label style={row}><span style={{ width: '64px' }}>Message</span>
          <input class="field" style={{ flex: 1 }} maxlength={200} value={message()} onInput={(e) => setMessage(e.currentTarget.value)} /></label>
        <Show when={error()}><span role="alert" style={{ color: 'var(--coral)' }}>{error()}</span></Show>
        <div style={row}>
          <Show when={old}><button type="button" class="field" style={{ color: 'var(--coral)' }} onClick={() => save(api.clearReminder(props.note.id))}>Remove Reminder</button></Show>
          <span style={{ flex: 1 }} />
          <button type="button" class="field" onClick={() => props.onClose()}>Cancel</button>
          <button type="submit" class="field" style={{ color: 'var(--accent)' }}>Set Reminder</button>
        </div>
      </form>
    </div>
  )
}
