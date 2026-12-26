import { open } from '@tauri-apps/plugin-dialog'
import { createEffect, createMemo, createSignal, For, Match, on, onCleanup, Show, Switch } from 'solid-js'
import { api, type ImportIssue, type ImportOptions, type ImportPreview, type ImportScan } from '../api'
import { Btn, CopyText, Field } from './ServerSync'
import { type Block, createAct } from './SyncPanel'

type Source = 'inkdrop' | 'obsidian' | 'markdown'
type Step =
  | { kind: 'source' }
  | { kind: 'preview'; scan: ImportScan; found: ImportPreview }
  | { kind: 'running'; done: number; total: number }
  | { kind: 'done'; created: number; already: number; issues: ImportIssue[]; logId?: string }

const SOURCES: [Source, string][] = [['inkdrop', 'Inkdrop'], ['obsidian', 'Obsidian vault'], ['markdown', 'Markdown files']]
const muted = { margin: 0, color: 'var(--text-2)' } as const
const line = { display: 'flex', gap: '8px', 'align-items': 'center' } as const
const count = (n: number, noun: string) => `${n.toLocaleString()} ${noun}${n === 1 ? '' : 's'}`

/** An SVG of Inkdrop as a PNG, which the vault can keep. Null for one the web view can't draw, and for HEIC: the
 * import lists those. Twice its size, so that its text stays sharp. */
const drawn = async (bytes: ArrayBuffer) => {
  const svg = new TextDecoder().decode(bytes)
  if (!svg.trimStart().startsWith('<')) return null
  try {
    const img = new Image()
    await new Promise((ok, no) => { img.onload = ok; img.onerror = no; img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}` })
    const canvas = Object.assign(document.createElement('canvas'), { width: img.naturalWidth * 2, height: img.naturalHeight * 2 })
    canvas.getContext('2d')!.drawImage(img, 0, 0, canvas.width, canvas.height)
    const png = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'))
    return png && new Uint8Array(await png.arrayBuffer())
  } catch { return null }
}

const Issues = (p: { list: ImportIssue[]; logId?: string; onOpen: (id: string) => void }) => {
  // Without a log there is no other place to see the rest.
  const shown = () => (p.logId ? p.list.slice(0, 200) : p.list)
  return (
    <Show when={p.list.length}>
      <div>
        <h3 style={{ margin: 0, 'font-size': '14px' }}>{count(p.list.length, 'thing')} to check</h3>
        <ul style={{ margin: '6px 0 0', padding: 0, 'list-style': 'none' }}>
          <For each={shown()}>{(i) => (
            <li style={{ ...line, 'align-items': 'baseline', padding: '6px 0', 'border-top': '1px solid var(--line)' }}>
              <span style={{ flex: 1, 'min-width': 0, 'overflow-wrap': 'anywhere', color: 'var(--text-2)' }}><b style={{ color: 'var(--text-strong)', 'font-weight': 600 }}>{i.noteTitle || 'Untitled'}</b> {i.message}</span>
              <Show when={i.noteId}>{(id) => <button aria-label={`Open ${i.noteTitle || 'Untitled'}`} onClick={() => p.onOpen(id())} style={{ color: 'var(--blue)' }}>Open</button>}</Show>
            </li>
          )}</For>
        </ul>
        <Show when={p.list.length > shown().length}><p style={muted}>and {(p.list.length - shown().length).toLocaleString()} more in the import log</p></Show>
      </div>
    </Show>
  )
}

/** Settings › Import: read a source, look at what it has, write its notes one by one. */
export default function ImportSection(props: { onBlock: (why: Block) => void; onOpen: (id: string) => void }) {
  let box!: HTMLDivElement
  const [source, setSource] = createSignal<Source>('inkdrop')
  const [step, setStep] = createSignal<Step>({ kind: 'source' })
  const at = <K extends Step['kind']>(kind: K) => step().kind === kind && (step() as Extract<Step, { kind: K }>)
  const { act, busy, setError, setNote, Outcome } = createAct()
  const [address, setAddress] = createSignal('http://localhost:19840')
  const [user, setUser] = createSignal('')
  const [password, setPassword] = createSignal('')
  const [atTop, setAtTop] = createSignal(false)
  const [keepDates, setKeepDates] = createSignal(true)
  const [withTrash, setWithTrash] = createSignal(false)
  const [cancelled, setCancelled] = createSignal(false)
  createEffect(() => props.onBlock(busy() ? 'busy' : false))

  // What was read stays in the app until it is let go, with Inkdrop's password.
  let scanId: number | undefined
  let gone = false
  const drop = async () => {
    const id = scanId
    scanId = undefined
    if (id !== undefined) await api.importDrop(id).catch(() => {})
  }
  onCleanup(() => { gone = true; void drop() })

  // The buttons of the last step are gone, and the keyboard with them.
  const title = () => {
    const s = step()
    if (s.kind === 'done') return `Imported ${count(s.created, 'new note')}`
    return { source: 'Import notes', preview: 'What was found', running: 'Importing' }[s.kind]
  }
  createEffect(on(createMemo(() => step().kind), () => box.focus(), { defer: true }))

  const restart = () => { void drop(); setError(''); setNote(''); setStep({ kind: 'source' }) }
  const pick = (to: Source) => { setSource(to); setPassword(''); restart() }

  const read = async (scanning: Promise<ImportScan>) => {
    setNote('Reading your notes…')
    try {
      const scan = await scanning
      scanId = scan.scanId
      if (gone) await drop() // closed meanwhile
      return scan
    } finally { setNote('') }
  }
  const preview = async (scanning: Promise<ImportScan>) => {
    const scan = await read(scanning)
    if (gone) return
    const found = await api.importPreview(scan.scanId)
    setAtTop(false); setKeepDates(true); setWithTrash(false)
    setStep({ kind: 'preview', scan, found })
  }
  const connect = () => {
    if (busy() || !address().trim() || !user() || !password()) return
    const secret = password()
    setPassword('') // it is needed once
    void act(() => preview(api.importInkdrop(address(), user(), secret))).then(() => {
      if (step().kind === 'source') box.querySelector<HTMLElement>('input[type=password]')?.focus()
    })
  }
  const chooseFolder = (title: string) => act(async () => {
    const folder = await open({ directory: true, title })
    if (typeof folder === 'string') await preview(api.importFolder(folder))
  })
  const chooseFiles = () => act(async () => {
    const files = await open({ multiple: true, title: 'Choose Markdown files', filters: [{ name: 'Markdown', extensions: ['md', 'markdown', 'txt'] }] })
    if (!files?.length) return
    const scan = await read(api.importFiles(files))
    if (!gone) await run(scan, { rootName: null, keepDates: true, includeTrashed: false }, "The rest of these files weren't imported.")
  })

  // An image can take minutes to come, and nothing is lost by leaving it. A note being written is waited for.
  let stopWaiting = () => {}
  const orCancel = <T,>(answer: Promise<T>) => new Promise<T | undefined>((ok, no) => { stopWaiting = () => ok(undefined); answer.then(ok, no) })
  const cancel = () => { setCancelled(true); stopWaiting() }
  const fetchImages = async (id: number, index: number) => {
    const images: (Uint8Array | null)[] = []
    const all = await api.importAttachments(id, index)
    while (images.length < all && !cancelled()) {
      const bytes = await orCancel(api.importImage(id, index, images.length))
      images.push(bytes?.byteLength ? await drawn(bytes) : null)
    }
    return images
  }
  const run = async (scan: ImportScan, options: ImportOptions, goOn = 'Import again to go on: notes already here are skipped.') => {
    setCancelled(false)
    const total = scan.count + (options.includeTrashed ? scan.trashed : 0)
    const issues = [...scan.issues]
    let created = 0
    let already = 0
    setStep({ kind: 'running', done: 0, total })
    try {
      for (let i = 0; i < total; i++) {
        const images = scan.version ? await fetchImages(scan.scanId, i) : []
        if (cancelled()) break
        const w = await api.importOne(scan.scanId, i, options, images)
        if (w.kind === 'created') { created++; issues.push(...w.issues) }
        else if (w.kind === 'failed') issues.push(w.issue)
        else already++
        setStep({ kind: 'running', done: i + 1, total })
      }
    } catch (e) {
      // First: a long list hides its end.
      issues.unshift({ noteTitle: 'Import stopped', message: `${String(e).replace(/^Error: /, '')}. ${goOn}`, noteId: null })
    }
    await drop()
    // Before the list is on screen: Open closes it.
    const log = issues.length ? await api.importLog(created, issues).catch((e) => { setError(`Couldn't save the import log: ${e}`) }) : undefined
    setStep({ kind: 'done', created, already, issues, logId: log?.id })
  }

  return (
    <>
      <fieldset disabled={busy()} style={{ margin: 0, padding: 0, border: 0, display: 'flex', gap: '20px' }}>
        <legend class="sr-only">Import from</legend>
        <For each={SOURCES}>{([id, name]) => (
          <label style={{ ...line, gap: '6px' }}><input type="radio" name="import-source" checked={source() === id} onChange={() => pick(id)} />{name}</label>
        )}</For>
      </fieldset>
      <div ref={box} role="group" aria-label={title()} tabindex="-1" style={{ outline: 'none', display: 'flex', 'flex-direction': 'column', gap: '14px' }}>
        <Switch>
          <Match when={at('source')}>
            <Switch>
              <Match when={source() === 'inkdrop'}>
                <p style={muted}>Waymark reads your notes from Inkdrop's local server, so notebooks, tags, statuses, pinned notes and images all come across. Inkdrop must be open on this computer.</p>
                <div style={{ padding: '10px 14px', 'border-radius': '8px', background: 'var(--bg-pane)', border: '1px solid var(--line)' }}>
                  <b style={{ 'font-weight': 600 }}>In Inkdrop, once:</b>
                  <ol style={{ ...muted, 'padding-left': '20px' }}>
                    <li>Open Preferences and turn on the local HTTP server.</li>
                    <li>Set a username and password, then restart Inkdrop.</li>
                  </ol>
                </div>
                <CopyText title="How to turn on Inkdrop's server" text="https://developers.inkdrop.app/data-access/local-http-server" />
                <Field label="Address" type="text" value={address()} onInput={setAddress} onEnter={connect} />
                <Field label="Username" type="text" value={user()} onInput={setUser} onEnter={connect} />
                <Field label="Password" value={password()} onInput={setPassword} onEnter={connect} />
                <Btn primary disabled={busy() || !address().trim() || !user() || !password()} onClick={connect}>Continue</Btn>
                <p style={muted}>Can't run the server? <button disabled={busy()} onClick={() => pick('markdown')} style={{ color: 'var(--blue)' }}>Import an exported Markdown folder instead</button></p>
              </Match>
              <Match when={source() === 'obsidian'}>
                <p style={muted}>Choose the vault's folder. Its folders become notebooks, and tags, links and images come across.</p>
                <Btn primary disabled={busy()} onClick={() => chooseFolder('Choose an Obsidian vault')}>Choose Vault…</Btn>
              </Match>
              <Match when={source() === 'markdown'}>
                <p style={muted}>Import a folder of Markdown files. Subfolders become notebooks, and tags and images come across.</p>
                <Btn primary disabled={busy()} onClick={() => chooseFolder('Choose a folder of Markdown files')}>Choose Folder…</Btn>
                <p style={muted}>Or add single .md or .txt files. They go to Unfiled.</p>
                <Btn disabled={busy()} onClick={chooseFiles}>Choose Files…</Btn>
              </Match>
            </Switch>
          </Match>
          <Match when={at('preview')}>{(p) => {
            const already = () => p().found.alreadyImported
            const fresh = () => p().found.notes - already()
            // ponytail: how many in the trash are here already isn't known, so with those the button can say too many.
            const wanted = () => fresh() + (withTrash() ? p().scan.trashed : 0)
            return (
              <>
                <Show when={p().scan.version}><p style={{ margin: 0, color: 'var(--teal)' }}>Connected to Inkdrop {p().scan.version} · {count(p().scan.count, 'note')} found</p></Show>
                <div style={{ display: 'grid', 'grid-template-columns': 'repeat(4, 1fr)', gap: '10px' }}>
                  <For each={(['notes', 'notebooks', 'tags', 'images'] as const)}>{(what) => (
                    <div style={{ padding: '8px 12px', 'border-radius': '8px', background: 'var(--bg-pane)', border: '1px solid var(--line)' }}>
                      <b style={{ 'font-size': '18px' }}>{p().found[what].toLocaleString()}</b><div style={muted}>{what}</div>
                    </div>
                  )}</For>
                </div>
                <Show when={p().found.recordings}><p style={muted}>Also {count(p().found.recordings, 'recording')}.</p></Show>
                <fieldset style={{ margin: 0, padding: 0, border: 0, display: 'flex', 'flex-direction': 'column', gap: '8px' }}>
                  <legend style={{ padding: 0, 'margin-bottom': '8px', 'font-weight': 600 }}>Put the notebooks</legend>
                  <label style={line}><input type="radio" name="import-where" checked={!atTop()} onChange={() => setAtTop(false)} /><span>Inside a notebook called <b>{p().scan.rootName}</b></span></label>
                  <label style={line}><input type="radio" name="import-where" checked={atTop()} onChange={() => setAtTop(true)} />At the top level, next to my notebooks</label>
                </fieldset>
                <label style={line}><input type="checkbox" checked={keepDates()} onChange={(e) => setKeepDates(e.currentTarget.checked)} />Keep created and edited dates</label>
                <Show when={p().scan.trashed}>
                  <label style={line}><input type="checkbox" checked={withTrash()} onChange={(e) => setWithTrash(e.currentTarget.checked)} />Include notes in Inkdrop's Trash ({p().scan.trashed.toLocaleString()})</label>
                </Show>
                <Show when={already()}>
                  <p style={muted}><b>Already imported {already().toLocaleString()} of these.</b> {fresh() ? `Only the ${count(fresh(), 'new note')} ${fresh() === 1 ? 'is' : 'are'} added.` : 'There are no new ones.'} Notes you changed in Waymark are never overwritten.</p>
                </Show>
                <Show when={p().found.possibleDuplicates}><p style={muted}>{count(p().found.possibleDuplicates, 'note')} may duplicate notes already in Waymark (same title and date).</p></Show>
                <Issues list={p().scan.issues} onOpen={props.onOpen} />
                <div style={line}>
                  <Btn disabled={busy()} onClick={restart}>Back</Btn>
                  <Btn primary disabled={busy() || !wanted()} onClick={() => act(() => run(p().scan, { rootName: atTop() ? null : p().scan.rootName, keepDates: keepDates(), includeTrashed: withTrash() }))}>Import {count(wanted(), 'Note')}</Btn>
                </div>
              </>
            )
          }}</Match>
          <Match when={at('running')}>{(s) => (
            <>
              <progress aria-label="Importing" max={s().total} value={s().done} style={{ width: '100%' }} />
              <p style={{ ...muted, 'font-variant-numeric': 'tabular-nums' }}>{s().done.toLocaleString()} of {count(s().total, 'note')}</p>
              <Btn disabled={cancelled()} onClick={cancel}>{cancelled() ? 'Cancelling…' : 'Cancel'}</Btn>
            </>
          )}</Match>
          <Match when={at('done')}>{(s) => (
            <>
              <h3 style={{ margin: 0, 'font-size': '15px' }}>{title()}</h3>
              <Show when={s().already}><p style={muted}>The other {s().already.toLocaleString()} {s().already === 1 ? 'was' : 'were'} already here.</p></Show>
              <Issues list={s().issues} logId={s().logId} onOpen={props.onOpen} />
              <div style={line}>
                <Show when={s().logId}>{(id) => <Btn onClick={() => props.onOpen(id())}>Show Import Log</Btn>}</Show>
                <Btn primary onClick={restart}>Done</Btn>
              </div>
            </>
          )}</Match>
        </Switch>
        <Outcome />
      </div>
    </>
  )
}
