import { createEffect, createResource, createSignal, onCleanup, Show } from 'solid-js'
import { api } from '../api'
import { saves } from '../lib/saves'
import { UnlockField } from './LockedNote'
import { Btn, Field } from './ServerSync'

const muted = { margin: 0, color: 'var(--text-2)' } as const

/** Settings › Agents: whether agents see Personal notes. */
export function AgentsSwitch() {
  const [agents, { mutate: setAgents, refetch: refetchAgents }] = createResource(() => api.agentsSeePersonal())
  const [error, setError] = createSignal('')
  return (
    <>
      <label style={{ display: 'flex', gap: '8px', 'align-items': 'center' }}>
        <input type="checkbox" checked={agents() ?? false}
          onChange={(e) => { const on = e.currentTarget.checked; setAgents(on); api.setAgentsSeePersonal(on).catch((x) => { setError(String(x)); refetchAgents() }) }} />
        Let agents see Personal notes
      </label>
      <Show when={error()}><p role="alert" style={{ margin: 0, color: 'var(--coral)' }}>{error()}</p></Show>
    </>
  )
}

/** Settings › General › Locked Notes: the lock password.
    `onBlock(true)`: a new recovery key is on screen or may be on its way, and leaving would lose it. */
export function LockSection(props: { onBlock: (on: boolean) => void }) {
  const [lock, { refetch }] = createResource(() => api.lockStatus())
  const [sync] = createResource(() => api.syncStatus())
  const [blockers] = createResource(() => api.lockBlockers().then(
    (names) => (names.length ? `Update Waymark on ${names.join(', ')} before locking notes` : ''), String))
  const [password, setPassword] = createSignal('')
  const [verify, setVerify] = createSignal('')
  const [old, setOld] = createSignal('')
  const [hint, setHint] = createSignal('')
  const [vaultKey, setVaultKey] = createSignal('')
  // The new recovery key: held only while it is on screen.
  const [newKey, setNewKey] = createSignal('')
  const [error, setError] = createSignal('')
  const [note, setNote] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const forget = () => { setPassword(''); setVerify(''); setOld(''); setHint(''); setVaultKey(''); setNewKey('') }
  onCleanup(forget)
  createEffect(() => props.onBlock(!!newKey() || busy()))

  const synced = () => !!(sync()?.folder || sync()?.server)
  const matches = () => !!password() && password() === verify()
  const act = async (f: () => Promise<unknown>) => {
    setError(''); setNote(''); setBusy(true)
    try { await f() } catch (e) { setError(String(e)) } finally { setBusy(false); await refetch() }
  }
  const setUp = (recovery: string | null) => act(async () => {
    const key = await api.setUpLock(password(), hint().trim() || null, recovery)
    forget()
    if (key) setNewKey(key)
  })
  const change = () => act(async () => {
    await api.changeLockPassword(old(), password())
    forget()
    setNote('Lock password changed.')
  })
  const merge = () => act(async () => {
    const [keep, gone] = lock()!.keys // oldest first
    // The dialog plugin makes confirm() async in the app: always await it.
    if (!await window.confirm(`Merge lock passwords? Notes locked with the newer password move to the older one${keep.hint ? ` (hint: ${keep.hint})` : ''}. The newer password stops working, and so does its lock recovery key: keep the older one's.`)) return
    await api.mergeLockKeys(keep.key_id, gone.key_id)
    setNote('Merged.')
  })

  return (
    <>
      <Show when={!newKey()} fallback={
        <>
          <h3 style={{ margin: 0, 'font-size': '14px' }}>Your lock recovery key</h3>
          <code style={{ 'font-size': '15px', padding: '12px', background: 'var(--bg)', 'border-radius': '6px', 'user-select': 'all', 'text-align': 'center' }}>{newKey()}</code>
          <p style={muted}>Save it somewhere safe. It is shown only once.</p>
          <Btn primary onClick={() => setNewKey('')}>Done</Btn>
        </>
      }>
        <Show when={lock()}>{(l) => (
          <Show when={l().set_up} fallback={
            <>
              <h3 style={{ margin: 0, 'font-size': '14px' }}>Set Lock Password</h3>
              <Show when={blockers()}><p style={{ margin: 0, color: 'var(--coral)' }}>{blockers()}</p></Show>
              <Field label="Password" value={password()} onInput={setPassword} />
              <Field label="Verify" value={verify()} onInput={setVerify} />
              <Field label="Hint (optional)" type="text" value={hint()} onInput={setHint} />
              <p style={muted}>Waymark can't open locked notes without the lock password or the recovery key.</p>
              <p class="label" style={{ margin: 0 }}>Copies made before locking stay in the sync files of devices that haven't synced since, and images already uploaded stay encrypted with your sync key, not your lock password.</p>
              <Show when={synced()} fallback={<Btn primary disabled={busy() || !sync() || !matches()} onClick={() => setUp(null)}>Set</Btn>}>
                <Field label="Enter your recovery key so it can also open locked notes" type="text" value={vaultKey()} onInput={setVaultKey} />
                <div style={{ display: 'flex', gap: '8px' }}>
                  <Btn primary disabled={busy() || !matches() || !vaultKey().trim()} onClick={() => setUp(vaultKey().trim())}>Set</Btn>
                  <Btn disabled={busy() || !matches()} onClick={() => setUp(null)}>I don't have it</Btn>
                </div>
              </Show>
            </>
          }>
            <Show when={l().keys.length > 1}>
              <div style={{ display: 'flex', gap: '8px', 'align-items': 'center' }}>
                <span style={{ flex: 1 }}>Two lock passwords are in use</span>
                <Btn disabled={busy()} onClick={merge}>Merge</Btn>
              </div>
            </Show>
            <Show when={l().keys.some((k) => !k.unlocked)}>
              <p style={muted}>{l().unlocked ? 'Enter the other lock password too.' : 'Locked notes are locked.'}</p>
              <UnlockField onUnlocked={refetch} />
            </Show>
            <Btn disabled={busy() || !l().unlocked} onClick={() => act(() => saves.lockNow())}>Lock Now</Btn>
            <details>
              <summary style={{ cursor: 'pointer', color: 'var(--muted)' }}>Change Password</summary>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '10px', 'margin-top': '10px' }}>
                <Field label="Current password" value={old()} onInput={setOld} />
                <Field label="New password" value={password()} onInput={setPassword} />
                <Field label="Verify" value={verify()} onInput={setVerify} />
                <Btn disabled={busy() || !old() || !matches()} onClick={change}>Change</Btn>
              </div>
            </details>
          </Show>
        )}</Show>
      </Show>
      <Show when={error()}><p role="alert" style={{ margin: 0, color: 'var(--coral)' }}>{error()}</p></Show>
      <Show when={note()}><p style={{ margin: 0, color: 'var(--teal)' }}>{note()}</p></Show>
    </>
  )
}

/** The lock password and the agents switch in a dialog of their own, until Settings has them. */
export default function PrivacyPanel(props: { onClose: () => void }) {
  const [blocked, setBlocked] = createSignal(false)
  return (
    <div role="dialog" aria-label="Privacy" onClick={(e) => { if (e.target === e.currentTarget && !blocked()) props.onClose() }}
      style={{ position: 'fixed', inset: 0, background: '#0008', display: 'flex', 'align-items': 'flex-start', 'justify-content': 'center', 'padding-top': '8vh', 'z-index': 10 }}>
      <div style={{ width: '460px', 'max-width': '92vw', 'max-height': '84vh', overflow: 'auto', background: 'var(--bg-raise)', border: '1px solid var(--line-strong)', 'border-radius': '10px', padding: '20px', display: 'flex', 'flex-direction': 'column', gap: '14px' }}>
        <div style={{ display: 'flex', 'align-items': 'center' }}>
          <h2 style={{ margin: 0, 'font-size': '15px', flex: 1 }}>Privacy</h2>
          <Show when={!blocked()}><button class="icon-btn" aria-label="Close" onClick={props.onClose}>×</button></Show>
        </div>
        <AgentsSwitch />
        <LockSection onBlock={setBlocked} />
      </div>
    </div>
  )
}
