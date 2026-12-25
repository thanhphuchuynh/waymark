import { createSignal, onCleanup, Show } from 'solid-js'
import { api } from '../api'
import { Btn, Field } from './ServerSync'

/** Unlocks by lock password or lock recovery key. */
export function UnlockField(props: { onUnlocked: () => unknown; stillLocked?: string }) {
  const [secret, setSecret] = createSignal('')
  const [recovery, setRecovery] = createSignal(false)
  const [error, setError] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  let gone = false
  onCleanup(() => { gone = true })
  const unlock = async () => {
    if (!secret() || busy()) return
    setError(''); setBusy(true)
    const byKey = recovery()
    try {
      await (byKey ? api.unlockRecovery(secret()) : api.unlock(secret()))
      setSecret('')
      await props.onUnlocked()
      // Still here: the secret opened another lock key than the one this note needs.
      if (!gone && props.stillLocked) setError(props.stillLocked)
    } catch (e) {
      const hints = byKey ? [] : (await api.lockStatus().catch(() => null))?.keys.flatMap((k) => (k.hint ? [k.hint] : [])) ?? []
      setError(hints.length ? `${e} (hint: ${hints.join(', ')})` : String(e))
    } finally { setBusy(false) }
  }
  return (
    <div style={{ display: 'flex', 'flex-direction': 'column', gap: '10px', width: '260px' }}>
      <Field label={recovery() ? 'Recovery key' : 'Password'} type={recovery() ? 'text' : 'password'} value={secret()} onInput={setSecret} onEnter={unlock} />
      <Btn primary disabled={busy() || !secret()} onClick={unlock}>Unlock</Btn>
      <button class="label" style={{ 'align-self': 'flex-start' }} onClick={() => { setRecovery(!recovery()); setSecret(''); setError('') }}>
        {recovery() ? 'Use lock password' : 'Use recovery key'}
      </button>
      <Show when={error()}><p role="alert" style={{ margin: 0, color: 'var(--coral)' }}>{error()}</p></Show>
    </div>
  )
}

/** Shown in place of the editor while no held key opens the note. */
export default function LockedNote(props: { onUnlocked: () => unknown }) {
  return (
    <div class="locked-note" style={{ flex: 1, display: 'flex', 'flex-direction': 'column', gap: '14px', 'align-items': 'center', 'justify-content': 'center' }}>
      <h2 style={{ margin: 0, 'font-size': '15px' }}>This note is locked</h2>
      <UnlockField onUnlocked={props.onUnlocked} stillLocked="This note was locked with the other lock password." />
    </div>
  )
}
