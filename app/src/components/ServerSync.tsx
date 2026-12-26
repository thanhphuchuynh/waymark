import { createResource, createSignal, For, type JSX, Show } from 'solid-js'
import { api, isSignedOut, serverLine, type SyncStatus } from '../api'

export const Field = (p: { label: string; value: string; onInput: (v: string) => void; type?: string; placeholder?: string; onEnter?: () => void }) => (
  <label style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
    <span class="label">{p.label}</span>
    <input class="field" type={p.type ?? 'password'} value={p.value} placeholder={p.placeholder}
      autocapitalize="off" autocorrect="off" spellcheck={false}
      onInput={(e) => p.onInput(e.currentTarget.value)} onKeyDown={(e) => { if (e.key === 'Enter') p.onEnter?.() }} />
  </label>
)
export const Btn = (p: { onClick: () => void; children: JSX.Element; primary?: boolean; disabled?: boolean; danger?: boolean; label?: string }) => (
  <button class="field" disabled={p.disabled} onClick={p.onClick} aria-label={p.label}
    style={{ 'align-self': 'flex-start', 'flex-shrink': 0, cursor: p.disabled ? 'default' : 'pointer', opacity: p.disabled ? 0.5 : 1,
      background: p.primary ? 'var(--accent)' : undefined, color: p.primary ? '#111418' : p.danger ? 'var(--coral)' : undefined, 'font-weight': p.primary ? 600 : 400 }}>
    {p.children}
  </button>
)
/** What came of a press. It stands at the end of a section, which can be out of sight: it is scrolled to when it comes. */
export const Message = (p: { text: string; error?: boolean }) => (
  <Show when={p.text}>
    <p role={p.error ? 'alert' : undefined} style={{ margin: 0, color: p.error ? 'var(--coral)' : 'var(--teal)' }}
      // Once it is on the page. jsdom can't scroll.
      ref={(el) => queueMicrotask(() => el.scrollIntoView?.({ block: 'nearest' }))}>{p.text}</p>
  </Show>
)
/** Text to paste somewhere else. Addresses too: this app can't open a browser. */
export const CopyText = (p: { title: string; text: string }) => {
  const [said, setSaid] = createSignal('')
  const copy = async () => {
    try { await navigator.clipboard.writeText(p.text); setSaid('Copied.') } catch (e) { setSaid(`Couldn't copy: ${e}`) }
  }
  return (
    <div style={{ display: 'flex', 'flex-direction': 'column', gap: '6px' }}>
      <div style={{ display: 'flex', 'align-items': 'center', gap: '10px' }}>
        <h3 style={{ margin: 0, 'font-size': '14px', flex: 1 }}>{p.title}</h3>
        <span role="status" style={{ color: 'var(--muted)' }}>{said()}</span>
        <Btn label={`Copy: ${p.title}`} onClick={copy}>Copy</Btn>
      </div>
      <pre style={{ margin: 0, padding: '8px 10px', 'border-radius': '6px', background: 'var(--bg)', 'font-family': 'var(--mono)', 'font-size': '12px', 'font-variant-ligatures': 'none', 'user-select': 'all', 'white-space': 'pre-wrap', 'overflow-wrap': 'anywhere' }}>{p.text}</pre>
    </div>
  )
}
export const ago = (ms: number) => { const d = Math.floor((Date.now() - ms) / 864e5); return !ms ? 'never' : d < 1 ? 'today' : `${d} days ago` }

/** Code points, as the runtime counts them. */
const longEnough = (p: string) => [...p].length >= 12
const muted = { margin: 0, color: 'var(--text-2)' } as const
const column = { display: 'flex', 'flex-direction': 'column', gap: '10px' } as const
const PASSWORD_CHANGED = 'Password changed. Use the new one from now on.'

/** Accounts whose set-up failed here: it may have made them all the same. Then the next sign-in brings the recovery key,
 * also without the code. The app remembers them until one works, so this outlives the panel too. */
const unseen = new Set<string>()

/** The "Waymark server" half of the sync panel: the sign-in form, or the signed-in account. */
export default function ServerSync(props: {
  status: SyncStatus
  busy: boolean
  act: (f: () => Promise<void>) => Promise<void>
  setNote: (s: string) => void
  refetch: () => unknown
  signingIn: boolean
  /** `'key'` when a recovery key may come back. */
  setSigningIn: (on: 'key' | 'busy' | false) => void
  onKey: (recoveryKey: string) => void
}) {
  const [server, setServer] = createSignal(props.status.server ?? '')
  const [user, setUser] = createSignal(props.status.user ?? '')
  const [password, setPassword] = createSignal('')
  const [code, setCode] = createSignal('')
  const [confirm, setConfirm] = createSignal('')
  const [old, setOld] = createSignal('')
  const [next, setNext] = createSignal('')
  const [next2, setNext2] = createSignal('')
  const [signOutOthers, setSignOutOthers] = createSignal(false)
  const [recoveryKey, setRecoveryKey] = createSignal('')
  const [adminCode, setAdminCode] = createSignal('')
  const [forgot, setForgot] = createSignal(false)

  const signedOut = () => isSignedOut(props.status)
  // The server is set before a sign-in is done: the form stays until then, and says what is going on.
  const account = () => !!props.status.server && !signedOut() && !props.signingIn
  /** A locked folder can't be moved: signing in would leave it behind. */
  const folderLocked = () => !!props.status.folder && props.status.locked
  const [devices, { refetch: refetchDevices }] = createResource(account, () =>
    api.serverDevices().catch((e) => { void props.act(async () => { throw e }); return [] }))

  const canSignIn = () => !props.busy && !folderLocked() && !!server() && !!user() && !!password()
    && (!code().trim() || (longEnough(password()) && password() === confirm()))
  const signIn = () => {
    if (!canSignIn()) return
    const { onKey, refetch, setSigningIn } = props
    void props.act(async () => {
      const who = `${server().trim().replace(/\/+$/, '')}|${user().trim().toLowerCase()}` // as the app tells accounts apart
      if (code().trim()) unseen.add(who)
      setSigningIn(unseen.has(who) ? 'key' : 'busy')
      try {
        const key = await api.serverSignIn(server(), user(), password(), code().trim() ? code() : null)
        unseen.delete(who)
        setPassword(''); setCode(''); setConfirm('')
        if (key) onKey(key)
        await refetch()
      } finally { setSigningIn(false) }
    })
  }
  const leave = () => props.act(async () => {
    // The dialog plugin makes confirm() async in the app: always await it.
    if (!await window.confirm('Sign out of this computer? Your notes stay on it. The server and your other devices aren’t changed.')) return
    await api.syncDisconnect(); await props.refetch()
  })
  const revoke = (id: string, name: string) => props.act(async () => {
    if (!await window.confirm(`Sign out “${name}”? It stops syncing and its files are removed from the server; its notes stay.`)) return
    // An error can also come once it is signed out: the list shows which.
    try { await api.serverRevokeDevice(id) } finally { await refetchDevices() }
  })

  const clearNew = () => { setOld(''); setNext(''); setNext2(''); setRecoveryKey(''); setAdminCode('') }
  const newOk = () => longEnough(next()) && next() === next2()
  const change = () => props.act(async () => {
    await api.serverChangePassword(old(), next(), signOutOthers())
    clearNew(); await refetchDevices(); props.setNote(PASSWORD_CHANGED)
  })
  const reset = () => props.act(async () => {
    await api.serverResetPassword(server(), user(), recoveryKey(), next(), adminCode().trim() ? adminCode() : null)
    clearNew(); setForgot(false); props.setNote(PASSWORD_CHANGED)
  })
  const newFields = () => (
    <>
      <Field label="New password (at least 12 characters)" value={next()} onInput={setNext} />
      <Field label="Confirm new password" value={next2()} onInput={setNext2} />
      <Show when={next2() && next() !== next2()}><span style={{ color: 'var(--coral)' }}>Passwords don't match</span></Show>
    </>
  )
  const forgotLink = () => (
    <button disabled={props.busy || !server() || !user()} onClick={() => { clearNew(); props.setNote(''); setForgot(true) }}
      style={{ 'align-self': 'flex-start', color: 'var(--muted)', cursor: 'pointer', 'text-decoration': 'underline', opacity: !server() || !user() ? 0.5 : 1 }}>
      Forgot password?
    </button>
  )

  return (
    <div style={column}>
      <Show when={!forgot()} fallback={
        <>
          <h3 style={{ margin: 0, 'font-size': '14px' }}>Forgot password</h3>
          <p style={muted}>Set a new password for {user()} with your recovery key.</p>
          <Field label="Recovery key" type="text" value={recoveryKey()} onInput={setRecoveryKey} />
          {newFields()}
          <Field label="Admin code (optional)" type="text" value={adminCode()} onInput={setAdminCode} />
          <p style={muted}>A computer that isn’t signed in needs a code from the server’s admin.</p>
          <div style={{ display: 'flex', gap: '8px' }}>
            <Btn primary disabled={props.busy || !recoveryKey() || !newOk()} onClick={reset}>Set Password</Btn>
            <Btn disabled={props.busy} onClick={() => { clearNew(); setForgot(false) }}>Cancel</Btn>
          </div>
        </>
      }>
        <Show when={account()} fallback={
          <>
            <Show when={signedOut()}>
              <span style={{ color: 'var(--accent)' }}>{serverLine(props.status)}</span>
              <p style={muted}>This computer was signed out. Sign in again to keep syncing.</p>
            </Show>
            <Field label="Server" type="text" placeholder="https://notes.example.com" value={server()} onInput={setServer} />
            <Field label="Username" type="text" value={user()} onInput={setUser} />
            <Field label="Password" value={password()} onInput={setPassword} onEnter={signIn} />
            <details>
              <summary style={{ cursor: 'pointer', color: 'var(--muted)' }}>First sign-in on a new account?</summary>
              <div style={{ ...column, 'margin-top': '10px' }}>
                <Field label="Setup code" type="text" value={code()} onInput={setCode} />
                <Show when={code().trim()}>
                  <Field label="Confirm password" value={confirm()} onInput={setConfirm} onEnter={signIn} />
                  <Show when={confirm() && confirm() !== password()}><span style={{ color: 'var(--coral)' }}>Passwords don't match</span></Show>
                </Show>
                <p style={muted}>The password you enter becomes the account’s password: use at least 12 characters.</p>
              </div>
            </details>
            <p style={muted}>One password signs you in and unlocks your notes. The server never receives it and can't read your notes.</p>
            <Show when={folderLocked()} fallback={
              <Show when={props.status.folder}>
                <p style={muted}>This computer syncs through a folder now. Signing in moves your vault to the server and leaves the folder as it is. Your other computers move when they sign in.</p>
              </Show>
            }>
              <p style={muted}>Unlock your sync folder first (choose Folder), so it can move to the server.</p>
            </Show>
            <Show when={!signedOut() && props.status.error}><span style={{ color: 'var(--coral)' }}>{props.status.error}</span></Show>
            <Btn primary disabled={!canSignIn()} onClick={signIn}>{props.signingIn ? 'Signing in…' : props.status.folder ? 'Sign In and Move Vault' : 'Sign In'}</Btn>
            {forgotLink()}
            <Show when={signedOut()}><Btn danger disabled={props.busy} onClick={leave}>Sign Out of This Computer</Btn></Show>
          </>
        }>
          <div style={{ display: 'flex', 'flex-direction': 'column', gap: '4px' }}>
            <span class="label">Server</span><code style={{ 'word-break': 'break-all' }}>{props.status.server}</code>
            <span class="label" style={{ 'margin-top': '8px' }}>Username</span><span>{props.status.user}</span>
            <span class="label" style={{ 'margin-top': '8px' }}>Status</span>
            <span style={{ color: props.status.error ? 'var(--coral)' : undefined }}>{serverLine(props.status)}</span>
            <span class="label" style={{ 'margin-top': '8px' }}>Devices</span>
            <For each={devices() ?? []}>{(d) => (
              <div style={{ display: 'flex', 'align-items': 'center', gap: '8px' }}>
                <span style={{ flex: 1 }}>{d.name}{d.thisDevice ? ' (this computer)' : ''} <span style={{ color: 'var(--muted)' }}>· {ago(d.lastSeen)}</span></span>
                <Show when={!d.thisDevice}><Btn label={`Sign out ${d.name}`} disabled={props.busy} onClick={() => revoke(d.id, d.name)}>Sign Out</Btn></Show>
              </div>
            )}</For>
          </div>
          <Btn primary disabled={props.busy} onClick={() => props.act(async () => {
            try { await api.syncNow() } finally { await props.refetch() }
            await refetchDevices()
          })}>Sync now</Btn>
          <details>
            <summary style={{ cursor: 'pointer', color: 'var(--muted)' }}>Change password</summary>
            <div style={{ ...column, 'margin-top': '10px' }}>
              <Field label="Current password" value={old()} onInput={setOld} />
              {newFields()}
              <label style={{ display: 'flex', gap: '8px', 'align-items': 'center' }}>
                <input type="checkbox" checked={signOutOthers()} onChange={(e) => setSignOutOthers(e.currentTarget.checked)} />
                Sign out my other devices
              </label>
              <Btn disabled={props.busy || !old() || !newOk()} onClick={change}>Change</Btn>
            </div>
          </details>
          {forgotLink()}
          <Btn danger disabled={props.busy} onClick={leave}>Sign Out of This Computer</Btn>
        </Show>
      </Show>
    </div>
  )
}
