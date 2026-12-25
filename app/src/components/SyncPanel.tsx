import { open } from '@tauri-apps/plugin-dialog'
import { createEffect, createResource, createSignal, For, onCleanup, Match, Show, Switch } from 'solid-js'
import { api } from '../api'
import ServerSync, { ago, Btn, Field } from './ServerSync'

type Step = { kind: 'status' } | { kind: 'setup'; folder: string } | { kind: 'unlock'; folder: string } | { kind: 'recovery'; key: string } | { kind: 'serverKey'; key: string }

/** Runs what a button asks for; `Outcome` shows how it went. */
const createAct = () => {
  const [error, setError] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const [note, setNote] = createSignal('')
  const act = async (f: () => Promise<void>) => {
    setError(''); setNote(''); setBusy(true)
    try { await f() } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  const Outcome = () => (
    <>
      <Show when={error()}><p role="alert" style={{ margin: 0, color: 'var(--coral)' }}>{error().replace(/^Error: /, '')}</p></Show>
      <Show when={note()}><p style={{ margin: 0, color: 'var(--teal)' }}>{note()}</p></Show>
    </>
  )
  return { act, busy, setError, setNote, Outcome }
}

/** Settings › Sync: choose a folder, create or unlock its encrypted vault, see status.
    `onBlock(true)`: a recovery key is on screen or on its way, and leaving would lose it. */
export function SyncSection(props: { onBlock: (on: boolean) => void }) {
  const [status, { refetch }] = createResource(() => api.syncStatus())
  // Keeps the status line current: a revoked device shows as signed out while the panel is open.
  const poll = setInterval(refetch, 5000)
  onCleanup(() => clearInterval(poll))
  const [step, setStep] = createSignal<Step>({ kind: 'status' })
  const [pass, setPass] = createSignal('')
  const [pass2, setPass2] = createSignal('')
  const { act, busy, setError, setNote, Outcome } = createAct()
  const [saved, setSaved] = createSignal(false)
  const [oldPass, setOldPass] = createSignal('')
  const [newPass, setNewPass] = createSignal('')
  const [picked, setPicked] = createSignal<'folder' | 'server'>()
  const mode = () => picked() ?? (status()?.server ? 'server' : 'folder')
  // A new folder vault's key, or a sign-in that may return one, is on its way.
  const [keyComing, setKeyComing] = createSignal(false)
  createEffect(() => props.onBlock(keyComing() || step().kind === 'recovery' || step().kind === 'serverKey'))
  const [devices, { refetch: refetchDevices }] = createResource(() => status()?.folder && !status()?.locked, () => api.syncDevices().catch(() => []))

  const choose = () => act(async () => {
    const folder = await open({ directory: true, title: 'Choose a folder to sync through (iCloud Drive, Dropbox, Syncthing…)' })
    if (typeof folder !== 'string') return
    setPass(''); setPass2('')
    setStep((await api.syncInspect(folder)) ? { kind: 'unlock', folder } : { kind: 'setup', folder })
  })
  const create = (folder: string) => act(async () => {
    if (pass() !== pass2()) throw new Error("The passphrases don't match.")
    setKeyComing(true)
    try {
      const key = await api.syncSetup(folder, pass())
      setPass(''); setPass2('')
      setStep({ kind: 'recovery', key })
    } finally { setKeyComing(false) }
    await refetch()
  })
  const unlock = (folder: string) => act(async () => {
    await api.syncUnlock(folder, pass())
    setPass('')
    await refetch()
    setStep({ kind: 'status' })
  })

  return (
    <>
      <Switch>
        <Match when={step().kind === 'status'}>
          <div style={{ display: 'flex', gap: '8px' }}>
            <For each={[['folder', 'Folder'], ['server', 'Waymark server']] as const}>{([m, label]) => (
              <button class="field" aria-pressed={mode() === m} disabled={busy()} onClick={() => { setPicked(m); setError(''); setNote('') }}
                style={{ flex: 1, cursor: 'pointer', background: mode() === m ? 'var(--bg-sel)' : undefined, 'font-weight': mode() === m ? 600 : 400 }}>{label}</button>
            )}</For>
          </div>
          <Show when={mode() === 'folder'} fallback={
            <Show when={status()}>{(st) => (
              <ServerSync status={st()} busy={busy()} act={act} setNote={setNote} refetch={refetch} setSigningIn={setKeyComing}
                onKey={(key) => setStep({ kind: 'serverKey', key })} />
            )}</Show>
          }>
          <Show when={!status()?.server} fallback={
            <p style={{ margin: 0, color: 'var(--text-2)' }}>This computer syncs with a Waymark server. Sign out of this computer first to sync with a folder.</p>
          }>
          <Show when={status()?.folder && !status()?.locked} fallback={
            <>
              <Show when={status()?.locked} fallback={
                <p style={{ margin: 0, color: 'var(--text-2)' }}>Pick a folder that another app already syncs between your computers: iCloud Drive, Dropbox, Syncthing or a network drive. Waymark stores only encrypted files there.</p>}>
                <p style={{ margin: 0, color: 'var(--text-2)' }}>Sync with <code>{status()!.folder}</code> is paused: enter the passphrase to continue.</p>
                <Btn primary onClick={() => setStep({ kind: 'unlock', folder: status()!.folder! })}>Unlock…</Btn>
              </Show>
              <Btn primary={!status()?.locked} disabled={busy()} onClick={choose}>Choose folder…</Btn>
            </>}>
            <div style={{ display: 'flex', 'flex-direction': 'column', gap: '4px' }}>
              <span class="label">Folder</span><code style={{ 'word-break': 'break-all' }}>{status()!.folder}</code>
              <span class="label" style={{ 'margin-top': '8px' }}>Last synced</span>
              <span>{status()!.lastSync ? new Date(status()!.lastSync!).toLocaleString() : 'not yet'}</span>
              <Show when={status()!.error}><span style={{ color: 'var(--coral)' }}>{status()!.error}</span></Show>
              <span class="label" style={{ 'margin-top': '8px' }}>Devices</span>
              <For each={devices() ?? []}>{(d) => (
                <div style={{ display: 'flex', 'align-items': 'center', gap: '8px' }}>
                  <span style={{ flex: 1 }}>{d.name}{d.thisDevice ? ' (this computer)' : ''} <span style={{ color: 'var(--muted)' }}>· {ago(d.lastSeen)}</span></span>
                  <Show when={!d.thisDevice}>
                    <button class="icon-btn" aria-label={`Forget ${d.name}`} title="Remove its files from the sync folder"
                      onClick={async () => {
                        // The dialog plugin makes confirm() async in the app: always await it.
                        if (await window.confirm(`Forget ${d.name}? Its sync files are removed; if it syncs again it starts over from a snapshot.`))
                          act(async () => { await api.syncForgetDevice(d.id); await refetchDevices() })
                      }}>×</button>
                  </Show>
                </div>
              )}</For>
            </div>
            <Btn primary disabled={busy()} onClick={() => act(async () => { await api.syncNow(); await refetch() })}>Sync now</Btn>
            <details>
              <summary style={{ cursor: 'pointer', color: 'var(--muted)' }}>Change passphrase</summary>
              <div style={{ display: 'flex', 'flex-direction': 'column', gap: '10px', 'margin-top': '10px' }}>
                <Field label="Current passphrase" value={oldPass()} onInput={setOldPass} />
                <Field label="New passphrase" value={newPass()} onInput={setNewPass} />
                <Btn disabled={busy()} onClick={() => act(async () => { await api.changePassphrase(oldPass(), newPass()); setOldPass(''); setNewPass(''); setNote('Passphrase changed. Other devices keep working.') })}>Change</Btn>
              </div>
            </details>
            <Btn danger disabled={busy()} onClick={() => act(async () => { await api.syncDisconnect(); await refetch() })}>Stop syncing on this computer</Btn>
          </Show>
          </Show>
          </Show>
        </Match>
        <Match when={step().kind === 'setup' && (step() as { folder: string })}>
          {(s) => (
            <>
              <p style={{ margin: 0, color: 'var(--text-2)' }}>New encrypted vault in <code>{s().folder}</code>. You'll need this passphrase on your other computers. If you forget it and lose the recovery key, synced notes can't be decrypted.</p>
              <Field label="Passphrase" value={pass()} onInput={setPass} />
              <Field label="Repeat passphrase" value={pass2()} onInput={setPass2} />
              <Btn primary disabled={busy() || pass().length < 8} onClick={() => create(s().folder)}>{busy() ? 'Creating…' : 'Create encrypted vault'}</Btn>
            </>
          )}
        </Match>
        <Match when={step().kind === 'unlock' && (step() as { folder: string })}>
          {(s) => (
            <>
              <p style={{ margin: 0, color: 'var(--text-2)' }}><code>{s().folder}</code> already holds a Waymark vault. Unlock it to merge its notes with the ones on this computer.</p>
              <Field label="Passphrase or recovery key" value={pass()} onInput={setPass} />
              <Btn primary disabled={busy() || !pass()} onClick={() => unlock(s().folder)}>{busy() ? 'Unlocking…' : 'Unlock'}</Btn>
            </>
          )}
        </Match>
        <Match when={step().kind === 'serverKey' && (step() as { key: string })}>
          {(s) => (
            <>
              <h3 style={{ margin: 0, 'font-size': '14px' }}>Save your recovery key</h3>
              <code style={{ 'font-size': '15px', padding: '12px', background: 'var(--bg)', 'border-radius': '6px', 'user-select': 'all', 'text-align': 'center' }}>{s().key}</code>
              <Btn onClick={() => act(async () => { await navigator.clipboard.writeText(s().key); setNote('Copied.') })}>Copy</Btn>
              <p style={{ margin: 0, color: 'var(--text-2)' }}>Save this recovery key. Waymark can't show it again.</p>
              <Btn primary onClick={() => { setStep({ kind: 'status' }); setNote('') }}>I’ve saved it</Btn>
            </>
          )}
        </Match>
        <Match when={step().kind === 'recovery' && (step() as { key: string })}>
          {(s) => (
            <>
              <p style={{ margin: 0, color: 'var(--text-2)' }}>Your recovery key. It unlocks your synced notes if you forget the passphrase. It is shown <b>only now</b>: store it in a password manager or on paper.</p>
              <code style={{ 'font-size': '15px', padding: '12px', background: 'var(--bg)', 'border-radius': '6px', 'user-select': 'all', 'text-align': 'center' }}>{s().key}</code>
              <label style={{ display: 'flex', gap: '8px', 'align-items': 'center' }}>
                <input type="checkbox" checked={saved()} onChange={(e) => setSaved(e.currentTarget.checked)} />
                I saved my recovery key somewhere safe
              </label>
              <Btn primary disabled={!saved()} onClick={() => { setStep({ kind: 'status' }); setSaved(false) }}>Done</Btn>
            </>
          )}
        </Match>
      </Switch>
      <Outcome />
    </>
  )
}

/** Settings › Export. */
export function ExportSection() {
  const { act, busy, setNote, Outcome } = createAct()
  const [exp, { refetch: refetchExport }] = createResource(() => api.exportStatus())
  const [keepMirrored, setKeepMirrored] = createSignal(false)
  const exportTo = () => act(async () => {
    const folder = await open({ directory: true, title: 'Export notes as Markdown files into…' })
    if (typeof folder !== 'string') return
    const r = await api.exportMarkdown(folder, keepMirrored())
    await refetchExport()
    setNote(`Exported ${r.written} notes${r.removed ? `, removed ${r.removed} stale files` : ''}.`)
  })

  return (
    <>
      <p style={{ margin: 0, color: 'var(--text-2)' }}>Every note as a plain <code>.md</code> file with frontmatter, in notebook folders. One-way: edits to those files don't come back.</p>
      <Show when={exp()?.mirror} fallback={
        <>
          <label style={{ display: 'flex', gap: '8px', 'align-items': 'center' }}>
            <input type="checkbox" checked={keepMirrored()} onChange={(e) => setKeepMirrored(e.currentTarget.checked)} />
            Keep this folder updated
          </label>
          <Btn disabled={busy()} onClick={exportTo}>Export to folder…</Btn>
        </>}>
        <span class="label">Mirroring to</span><code style={{ 'word-break': 'break-all' }}>{exp()!.mirror}</code>
        <Btn disabled={busy()} onClick={() => act(async () => { await api.exportStopMirror(); await refetchExport() })}>Stop mirroring</Btn>
      </Show>
      <Outcome />
    </>
  )
}

/** Sync and Export in a dialog of their own, until Settings has them. */
export default function SyncPanel(props: { onClose: () => void }) {
  const [blocked, setBlocked] = createSignal(false)
  return (
    <div role="dialog" aria-label="Sync" onClick={(e) => { if (e.target === e.currentTarget && !blocked()) props.onClose() }}
      style={{ position: 'fixed', inset: 0, background: '#0008', display: 'flex', 'align-items': 'flex-start', 'justify-content': 'center', 'padding-top': '12vh', 'z-index': 10 }}>
      <div style={{ width: '460px', 'max-width': '92vw', background: 'var(--bg-raise)', border: '1px solid var(--line-strong)', 'border-radius': '10px', padding: '20px', display: 'flex', 'flex-direction': 'column', gap: '14px' }}>
        <div style={{ display: 'flex', 'align-items': 'center' }}>
          <h2 style={{ margin: 0, 'font-size': '15px', flex: 1 }}>Sync</h2>
          <Show when={!blocked()}><button class="icon-btn" aria-label="Close" onClick={props.onClose}>×</button></Show>
        </div>
        <SyncSection onBlock={setBlocked} />
        <h2 style={{ margin: 0, 'font-size': '15px' }}>Export</h2>
        <ExportSection />
      </div>
    </div>
  )
}
