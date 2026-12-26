import '@fontsource/inter/400.css'
import '@fontsource/inter/500.css'
import '@fontsource/inter/600.css'
import '@fontsource/jetbrains-mono/400.css'
import 'katex/dist/katex.min.css'
import './theme.css'
import { invoke } from '@tauri-apps/api/core'
import { render } from 'solid-js/web'
import App from './App'
import { installFakeVault } from './test/fakeVault'

const fake = installFakeVault()
const body = `# Sync protocol

Each device writes **encrypted change files** to shared storage.

## Steps
- [x] Pick Loro for CRDTs
- [ ] Batch changes per 30 s
- [ ] Compact old files

\`\`\`rust
fn flush(&mut self) -> Result<()> { todo!() }
\`\`\`

See [[Encryption design]].`
const seed = async () => {
  const work: string = await invoke('create_notebook', { name: 'Work', parent: null })
  const wm: string = await invoke('create_notebook', { name: 'waymark', parent: work })
  await invoke('create_notebook', { name: 'Personal', parent: null })
  const mk = async (title: string, nb: string | null, text: string, patch: object) => {
    const m: any = await invoke('create_note', { notebookId: nb })
    await invoke('set_title', { id: m.id, title })
    await invoke('apply_edit', { id: m.id, changes: [{ from: 0, to: 0, insert: text }] })
    await invoke('update_meta', { id: m.id, patch })
  }
  await mk('Encryption design', wm, '# Encryption design\n\nArgon2id → master key, XChaCha20-Poly1305 per file.', { status: 'on_hold', tags: ['crypto'] })
  await mk('MCP tools', wm, '# MCP tools\n\nsearch_notes, read_note, create_note, update_note.', { status: 'completed', tags: ['agents'] })
  await mk('Sync protocol', wm, body, { status: 'active', tags: ['sync', 'design'], pinned: true })
  await mk('Groceries', null, '- oat milk\n- coffee', {})
  for (const n of fake.notes.values()) if (n.meta.title === 'MCP tools') n.meta = { ...n.meta, agent: true } // as if an agent edited it
  localStorage.setItem('waymark.expanded', JSON.stringify([work, wm]))
}
seed().then(() => render(() => <App />, document.getElementById('root') as HTMLElement))

// ?open=Title opens a note; &split also opens it in a second pane (used for screenshots).
const params = new URLSearchParams(location.search)
const want = params.get('open')
if (want) {
  const tryOpen = () => {
    const row = [...document.querySelectorAll('nav button.row')].find((b) => b.textContent?.includes(want)) as HTMLElement | undefined
    if (!row) return setTimeout(tryOpen, 50)
    row.click()
    if (params.has('split')) setTimeout(() => (document.querySelector('[aria-label="Open in split pane"]') as HTMLElement)?.click(), 200)
  }
  tryOpen()
}
if (params.has('sync')) setTimeout(() => (document.querySelector('[aria-label="Sync settings"]') as HTMLElement)?.click(), 300)
