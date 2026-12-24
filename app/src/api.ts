import { invoke } from '@tauri-apps/api/core'

export type Status = 'active' | 'on_hold' | 'completed' | 'dropped'

export interface NoteMeta {
  id: string
  title: string
  notebookId: string | null
  tags: string[]
  status: Status | null
  pinned: boolean
  trashed: boolean
  createdAt: number
  updatedAt: number
  /** Last changed by an agent through MCP. */
  agent?: boolean
}
export interface NoteSummary {
  meta: NoteMeta
  snippet: string
  /** Set when a search matched only text made from an image or recording. */
  foundIn?: 'image' | 'recording' | null
}
export interface NoteWithBody { meta: NoteMeta; body: string; version: string }
/** UTF-16 offsets into the body before this batch; sorted, non-overlapping. */
export interface TextChange { from: number; to: number; insert: string }
export interface MetaPatch {
  notebookId?: string | null
  tags?: string[]
  status?: Status | null
  pinned?: boolean
}
export interface Notebook { id: string; name: string; children: Notebook[] }
export interface TagDef { name: string; color: string }
export interface NoteFilter {
  notebookId?: string | null
  tag?: string | null
  status?: Status | null
  trashed: boolean
}

export interface Device { id: string; name: string; lastSeen: number; thisDevice: boolean }
export interface SyncStatus { folder: string | null; server: string | null; user: string | null; locked: boolean; lastSync: number | null; error: string | null }
export interface SyncReport { sent: number; received: number; skipped: number }

export const api = {
  createNote: (notebookId?: string | null) => invoke<NoteMeta>('create_note', { notebookId: notebookId ?? null }),
  note: (id: string) => invoke<NoteWithBody>('note', { id }),
  applyEdit: (id: string, changes: TextChange[], base?: string) =>
    invoke<{ meta: NoteMeta; version: string }>('apply_edit', { id, changes, base: base ?? null }),
  setTitle: (id: string, title: string) => invoke<NoteMeta>('set_title', { id, title }),
  updateMeta: (id: string, patch: MetaPatch) => invoke<NoteMeta>('update_meta', { id, patch }),
  trashNote: (id: string) => invoke<NoteMeta>('trash_note', { id }),
  restoreNote: (id: string) => invoke<NoteMeta>('restore_note', { id }),
  emptyTrash: () => invoke<number>('empty_trash'),
  listNotes: (filter: NoteFilter) => invoke<NoteSummary[]>('list_notes', { filter }),
  search: (query: string) => invoke<NoteSummary[]>('search', { query }),
  notebooks: () => invoke<Notebook[]>('notebooks'),
  createNotebook: (name: string, parent?: string | null) => invoke<string>('create_notebook', { name, parent: parent ?? null }),
  renameNotebook: (id: string, name: string) => invoke<void>('rename_notebook', { id, name }),
  moveNotebook: (id: string, parent: string | null) => invoke<void>('move_notebook', { id, parent }),
  deleteNotebook: (id: string) => invoke<void>('delete_notebook', { id }),
  tags: () => invoke<TagDef[]>('tags'),
  setTagColor: (name: string, color: string) => invoke<void>('set_tag_color', { name, color }),
  addImage: (bytes: Uint8Array) => invoke<string>('add_image', bytes),
  syncStatus: () => invoke<SyncStatus>('sync_status'),
  saveStatus: () => invoke<string | null>('save_status'),
  vaultProblems: () => invoke<string[]>('vault_problems'),
  syncDevices: () => invoke<Device[]>('sync_devices'),
  syncForgetDevice: (id: string) => invoke<void>('sync_forget_device', { id }),
  exportMarkdown: (folder: string, mirror: boolean) => invoke<{ written: number; removed: number }>('export_markdown', { folder, mirror }),
  exportStatus: () => invoke<{ mirror: string | null }>('export_status'),
  exportStopMirror: () => invoke<void>('export_stop_mirror'),
  syncInspect: (folder: string) => invoke<boolean>('sync_inspect', { folder }),
  syncSetup: (folder: string, passphrase: string) => invoke<string>('sync_setup', { folder, passphrase }),
  syncUnlock: (folder: string, secret: string) => invoke<void>('sync_unlock', { folder, secret }),
  syncNow: () => invoke<SyncReport>('sync_now'),
  syncDisconnect: () => invoke<void>('sync_disconnect'),
  changePassphrase: (old: string, next: string) => invoke<void>('change_passphrase', { old, new: next }),
  serverSignIn: (url: string, user: string, password: string, setupCode: string | null) => invoke<string | null>('server_sign_in', { url, user, password, setupCode }),
  serverDevices: () => invoke<Device[]>('server_devices'),
  serverRevokeDevice: (id: string) => invoke<void>('server_revoke_device', { id }),
  serverChangePassword: (old: string, next: string, signOutOthers: boolean) => invoke<void>('server_change_password', { old, new: next, signOutOthers }),
  serverResetPassword: (url: string, user: string, recoveryKey: string, next: string, code: string | null) => invoke<void>('server_reset_password', { url, user, recoveryKey, new: next, code }),
}

/** A server account this computer can no longer use until the user signs in again. */
export const isSignedOut = (s: SyncStatus) => !!s.server && (s.locked || !!s.error?.includes('signed out of the server'))

/** A server account's status, worded as in the Mac app. */
export function serverLine(s: SyncStatus, now = Date.now()) {
  if (isSignedOut(s)) return 'Signed out — sign in again'
  if (s.error) return `Sync failed · ${s.error}`
  const secs = (now - (s.lastSync ?? 0)) / 1000
  const when = !s.lastSync ? 'never' : secs < 60 ? 'just now' : secs < 3600 ? `${Math.floor(secs / 60)} min ago` : new Date(s.lastSync).toLocaleString()
  return `Synced ${when} · changes arrive instantly`
}
