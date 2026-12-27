// In-memory stand-in for the Rust Vault, served through Tauri's IPC mock.
// Mirrors the behaviors the UI relies on; the real Vault is covered by Rust tests.
import { mockIPC } from '@tauri-apps/api/mocks'
import type { ImportIssue, ImportPreview, ImportScan, LinkEdit, NoteFilter, NoteMeta, Notebook, OnRename, TextChange, UnsavedKey } from '../api'
import { DEFAULTS, type SettingsPatch } from '../lib/settings'

type Book = { id: string; name: string; parent: string | null }

export function installFakeVault() {
  const notes = new Map<string, { meta: NoteMeta; body: string }>()
  const books: Book[] = []
  const tags: Record<string, string> = {}
  const away: string[] = []
  /** An older text of a note, to give it a second version. */
  const older = new Map<string, string>()
  const locks = { refuse: '' }
  /** Notes whose file can't be removed: Empty Trash fails, but deletes the others. */
  const stuck = new Set<string>()
  const daily = { template: null as string | null }
  const rename = { on: 'ask' as OnRename }
  // `notice` is answered once, by whichever settings call comes next.
  const settings = { value: structuredClone(DEFAULTS), notice: null as string | null, refuse: false }
  const takeNotice = () => { const n = settings.notice; settings.notice = null; return n }
  let seq = 0
  const sync = { pickedFolder: '' as string | null, pickedFiles: [] as string[], unsavedKey: null as UnsavedKey | null, existing: false, mirror: null as string | null, saveError: null as string | null, forgetError: null as string | null, unreadable: [] as string[], devices: [] as { id: string; name: string; lastSeen: number; thisDevice: boolean }[], calls: [] as { cmd: string; args: any }[], status: { server: null as string | null, user: null as string | null, folder: null as string | null, locked: false, lastSync: null as number | null, error: null as string | null } }
  const now = () => Date.now() + seq
  /** A folder of three notes. `one` and `image` answer for `import_one` and `import_image`. */
  const imports = {
    scan: { scanId: 7, count: 3, trashed: 0, rootName: 'From notes', version: null, issues: [] } as ImportScan,
    found: { notes: 3, notebooks: 2, images: 4, recordings: 0, tags: 5, alreadyImported: 0, skippedLocked: 0, trashedAvailable: 0, possibleDuplicates: 0 } as ImportPreview,
    attachments: 1, refuse: '', logError: '', wait: undefined as Promise<void> | undefined,
    one: (index: number): unknown => ({ kind: 'created', noteId: add(`Imported ${index}`, null), issues: [] as ImportIssue[] }),
    image: (_attachment: number): unknown => new ArrayBuffer(0),
  }
  const scanned = async () => {
    await imports.wait
    if (imports.refuse) throw imports.refuse
    return structuredClone(imports.scan)
  }
  const desc = (id: string): string[] => [id, ...books.filter((b) => b.parent === id).flatMap((b) => desc(b.id))]
  const tree = (parent: string | null): Notebook[] =>
    books.filter((b) => b.parent === parent).map((b) => ({ id: b.id, name: b.name, children: tree(b.id) }))
  const summary = (id: string) => ({ meta: notes.get(id)!.meta, snippet: notes.get(id)!.body.slice(0, 160) })
  const get = (id: string) => { const n = notes.get(id); if (!n) throw new Error(`not found: note ${id}`); return n }
  const live = (id: string | null) => { const n = id ? notes.get(id) : undefined; return n?.meta.template && !n.meta.trashed ? n : undefined }
  const add = (title: string, notebookId: string | null, body = '', over: Partial<NoteMeta> = {}) => {
    const id = `n${seq++}`
    notes.set(id, { body, meta: { id, title, notebookId, tags: [], status: null, pinned: false, trashed: false, createdAt: now(), updatedAt: now(), template: false, due: null, reminder: null, ...over } })
    return id
  }
  const fromTemplate = (templateId: string | null, title: string | null, notebookId: string | null, date: string, time: string) => {
    const t = live(templateId)
    if (!t) throw "That note isn't a template"
    const fill = (s: string, name: string) => s.replace(/\{\{(title|date|time)\}\}/g, (_, k) => ({ title: name, date, time })[k as 'title' | 'date' | 'time'])
    const name = title ?? fill(t.meta.title, '').replace('{{cursor}}', '').trim()
    const text = fill(t.body, name)
    const at = text.indexOf('{{cursor}}')
    const id = add(name, notebookId, text.split('{{cursor}}').join(''), { tags: t.meta.tags, status: t.meta.status })
    return { id, cursor: at < 0 ? null : at, created: true }
  }
  const splice = (body: string, changes: TextChange[]) => [...changes].reverse().reduce((t, c) => t.slice(0, c.from) + c.insert + t.slice(c.to), body)
  /** The live notes that link to `old`, once note `id` has another title. */
  const linking = (id: string, old: string) => old && get(id).meta.title !== old ? [...notes.values()].filter((n) => !n.meta.trashed && !n.meta.locked && n.body.includes(`[[${old}]]`)) : []
  const renameLinks = (id: string, old: string): LinkEdit[] => linking(id, old).map((n) => {
    const { title } = get(id).meta, undo: TextChange[] = []
    const words = n.body.split(`[[${old}]]`)
    n.body = words.join(`[[${title}]]`)
    words.slice(0, -1).reduce((at, w) => {
      undo.push({ from: at + w.length + 2, to: at + w.length + 2 + title.length, insert: old })
      return at + w.length + title.length + 4
    }, 0)
    n.meta = { ...n.meta, updatedAt: now() }
    return { id: n.meta.id, title, version: String(seq), undo }
  })
  const touch = (id: string) => { get(id).meta = { ...get(id).meta, updatedAt: now() } ; return get(id).meta }

  mockIPC((cmd, a: any) => {
    seq++
    sync.calls.push({ cmd, args: a })
    switch (cmd) {
      case 'settings_get': return { settings: structuredClone(settings.value), notice: takeNotice() }
      case 'settings_set': {
        if (settings.refuse) throw 'disk full'
        const p = a.patch as SettingsPatch
        Object.assign(settings.value.editor, p.editor)
        Object.assign(settings.value.appearance, p.appearance)
        Object.assign(settings.value.layout, p.layout)
        return takeNotice()
      }
      case 'agent_status': return { running: true }
      case 'plugin:app|version': return '0.1.0'
      case 'create_note': return notes.get(add('', a.notebookId))!.meta
      case 'set_template': {
        const n = get(a.id)
        if (a.on && n.meta.locked) throw "A locked note can't be a template"
        // As the core: a template shows no due date or reminder, and the time of the last edit stays.
        n.meta = { ...n.meta, template: a.on, ...(a.on && { due: null, reminder: null }) }
        return n.meta
      }
      case 'new_from_template': return fromTemplate(a.templateId, a.title, a.notebookId, a.date, a.time)
      case 'daily_note': {
        const found = [...notes.values()].find((n) => !n.meta.trashed && !n.meta.template && n.meta.title === a.date)
        if (found) return { id: found.meta.id, cursor: null, created: false }
        return live(daily.template) ? fromTemplate(daily.template, a.date, a.notebookId, a.date, a.time) : { id: add(a.date, a.notebookId), cursor: null, created: true }
      }
      case 'daily_template': return daily.template
      case 'set_daily_template': daily.template = a.id; return null
      case 'note':
        if (away.includes(a.id)) throw 'the note is locked'
        return { meta: get(a.id).meta, body: get(a.id).body, version: String(seq) }
      case 'apply_edit': {
        const n = get(a.id)
        if (locks.refuse) throw locks.refuse
        n.body = splice(n.body, a.changes)
        return { meta: touch(a.id), version: String(seq), held: away.includes(a.id) }
      }
      case 'set_title': get(a.id).meta = { ...get(a.id).meta, title: a.title }; return touch(a.id)
      case 'update_meta': {
        const p = a.patch
        const m = { ...get(a.id).meta }
        if ('notebookId' in p) m.notebookId = p.notebookId
        if ('status' in p) m.status = p.status
        if ('pinned' in p) m.pinned = p.pinned
        if (p.tags) { m.tags = [...new Set(p.tags.map((t: string) => t.trim().toLowerCase()).filter(Boolean))] as string[]; m.tags.forEach((t) => (tags[t] ??= '#7AA7FF')) }
        get(a.id).meta = m
        return touch(a.id)
      }
      case 'trash_note': get(a.id).meta = { ...get(a.id).meta, trashed: true }; return touch(a.id)
      case 'restore_note': {
        const m = get(a.id).meta
        const orphan = m.notebookId && !books.some((b) => b.id === m.notebookId)
        get(a.id).meta = { ...m, trashed: false, notebookId: orphan ? null : m.notebookId }
        return touch(a.id)
      }
      case 'empty_trash': {
        const gone = [...notes.values()].filter((n) => n.meta.trashed && !stuck.has(n.meta.id))
        gone.forEach((n) => notes.delete(n.meta.id))
        if (stuck.size) throw 'io: The file is in use'
        return gone.length
      }
      case 'list_notes': {
        const f = a.filter as NoteFilter
        const inBooks = f.notebookId ? desc(f.notebookId) : null
        return [...notes.values()].filter((n) => n.meta.trashed === f.trashed && (!inBooks || inBooks.includes(n.meta.notebookId ?? '')) && (!f.tag || n.meta.tags.includes(f.tag)) && (!f.status || n.meta.status === f.status)).map((n) => summary(n.meta.id))
      }
      case 'search': {
        const words = String(a.query).toLowerCase().replace(/["*()^]/g, ' ').split(/\s+/).filter((w) => w && !w.includes(':') && w !== '-')
        const templates = /\btemplate:yes\b/.test(a.query)
        return [...notes.values()].filter((n) => !n.meta.trashed && !!n.meta.template === templates && (words.length || templates) && words.every((w) => (n.meta.title + ' ' + n.body).toLowerCase().includes(w))).map((n) => summary(n.meta.id))
      }
      // No links: tests that need them mock the calls themselves.
      case 'backlinks':
      case 'unlinked_mentions': get(a.id); return []
      case 'link_mention': return false
      case 'history': return a.before ? [] : ['v1', ...(older.has(a.id) ? ['v0'] : [])].map((version) => ({ version, at: get(a.id).meta.updatedAt, device: null, agent: null, import: null, added: 0, removed: 0 }))
      case 'on_rename': return rename.on
      case 'set_on_rename': rename.on = a.on; return null
      case 'renamed':
        if (get(a.id).meta.title.includes(']]')) return null
        return { ask: rename.on === 'ask' ? linking(a.id, a.oldTitle).length : 0, edits: rename.on === 'always' ? renameLinks(a.id, a.oldTitle) : [] }
      case 'rename_links': return renameLinks(a.id, a.oldTitle)
      case 'undo_rename_links': return (a.edits as LinkEdit[]).map((e) => { get(e.id).body = splice(get(e.id).body, e.undo); return touch(e.id).id })
      case 'version_text': return a.version === 'v0' ? older.get(a.id) : get(a.id).body
      case 'version_changes': return get(a.id).body.split('\n').map((text) => ({ kind: 'same', text }))
      case 'restore_version': get(a.id).body = older.get(a.id)!; return touch(a.id)
      case 'notebooks': return tree(null)
      case 'create_notebook': { const id = `b${seq}`; books.push({ id, name: a.name, parent: a.parent }); return id }
      case 'rename_notebook': books.find((b) => b.id === a.id)!.name = a.name; return null
      case 'move_notebook': books.find((b) => b.id === a.id)!.parent = a.parent; return null
      case 'delete_notebook': {
        const gone = desc(a.id)
        notes.forEach((n) => { if (gone.includes(n.meta.notebookId ?? '')) n.meta = { ...n.meta, trashed: true } })
        for (let i = books.length - 1; i >= 0; i--) if (gone.includes(books[i].id)) books.splice(i, 1)
        return null
      }
      case 'agents_see_personal': return false
      case 'quit_ready':
      case 'recovery_key_shown': return null
      case 'locked_away': return away
      case 'lock_status': return { set_up: false, unlocked: false, keys: [] }
      case 'lock_blockers': return []
      case 'tags': return Object.entries(tags).map(([name, color]) => ({ name, color }))
      case 'set_tag_color': tags[a.name] = a.color; return null
      case 'add_image': return 'a'.repeat(64)
      case 'plugin:dialog|open': return a.options.multiple ? sync.pickedFiles : sync.pickedFolder
      case 'import_folder':
      case 'import_files':
      case 'import_inkdrop': return scanned()
      case 'import_preview': return { ...imports.found }
      case 'import_attachments': return imports.attachments
      case 'import_image': return imports.image(a.attachment)
      case 'import_one': return imports.one(a.index)
      case 'import_log': if (imports.logError) throw imports.logError; return { id: 'log' }
      case 'import_drop': return null
      case 'sync_status': return sync.status
      case 'export_markdown': sync.mirror = a.mirror ? (a.folder as string) : null; return { written: 3, removed: 0 }
      case 'export_status': return { mirror: sync.mirror }
      case 'save_status': return sync.saveError
      case 'vault_problems': return sync.unreadable
      case 'sync_devices': return sync.devices
      case 'sync_forget_device':
        sync.devices = sync.devices.filter((d) => d.id !== a.id)
        if (sync.forgetError) throw sync.forgetError
        return null
      case 'export_stop_mirror': sync.mirror = null; return null
      case 'sync_inspect': return sync.existing
      case 'sync_setup': sync.status = { ...sync.status, folder: a.folder, lastSync: Date.now() }; return 'ABCD-EFGH-JKMN-PQRS'
      case 'sync_unlock':
        if (a.secret !== 'correct horse') throw 'wrong passphrase or recovery key'
        sync.status = { ...sync.status, folder: a.folder, locked: false, lastSync: Date.now() }
        return null
      case 'sync_now': sync.status = { ...sync.status, lastSync: Date.now() }; return { sent: 0, received: 0, skipped: 0, stuck: null }
      case 'sync_disconnect': sync.status = { server: null, user: null, folder: null, locked: false, lastSync: null, error: null }; return null
      case 'change_passphrase': if (a.old !== 'correct horse') throw 'the current passphrase is wrong'; return null
      case 'server_sign_in':
        if (a.password !== 'correct horse battery') throw 'wrong username or password'
        sync.status = { ...sync.status, folder: null, server: a.url, user: a.user, locked: false, error: null, lastSync: Date.now() }
        return a.setupCode ? 'WXYZ-2345-6789-ABCD' : null
      case 'unsaved_recovery_key': return sync.unsavedKey
      case 'recovery_key_saved': if (a.key === sync.unsavedKey?.key) sync.unsavedKey = null; return null
      case 'server_devices': return sync.devices
      case 'server_revoke_device': sync.devices = sync.devices.filter((d) => d.id !== a.id); return null
      case 'server_change_password': if (a.old !== 'correct horse battery') throw 'the current password is wrong'; return null
      case 'server_reset_password': if (a.recoveryKey !== 'WXYZ-2345-6789-ABCD') throw 'wrong recovery key'; return null
      default: throw new Error(`unmocked command ${cmd}`)
    }
  }, { shouldMockEvents: true })
  return { notes, books, imports, sync, away, locks, older, daily, rename, settings, stuck }
}
