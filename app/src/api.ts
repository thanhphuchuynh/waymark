import { invoke } from '@tauri-apps/api/core'
import { localTime } from './lib/reminders'
import type { Settings, SettingsPatch } from './lib/settings'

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
  /** `YYYY-MM-DD`. */
  due?: string | null
  reminder?: Reminder | null
  /** Sealed with the lock key; title and metadata stay readable. */
  locked?: boolean
  /** New notes can be made from it. */
  template?: boolean
}
/** A note to open in the editor. `cursor` is UTF-16; `created` is false when it was there already. */
export interface OpenedNote { id: string; cursor: number | null; created: boolean }
export type Repeat = 'none' | 'daily' | 'weekdays' | 'weekly' | 'monthly' | 'yearly'
export interface Reminder {
  /** Changes on every edit. */
  gen: string
  /** The first occurrence, `YYYY-MM-DDTHH:MM` in `zone`. */
  at: string
  zone: string
  repeat: Repeat
  message: string | null
  /** Made from the due date, and follows it. */
  fromDue: boolean
}
export type ReminderBucket = 'overdue' | 'today' | 'upcoming'
/** What a reminder is doing now; times are ms since the epoch. */
export interface ReminderView {
  dueAt: number | null
  dueKey: string | null
  nextAt: number | null
  nextKey: string | null
  missed: number
  bucket: ReminderBucket
}
export type DueBucket = 'overdue' | 'today' | 'week' | 'later'
export interface NoteSummary {
  meta: NoteMeta
  snippet: string
  /** Set when a search matched only text made from an image or recording. */
  foundIn?: 'image' | 'recording' | null
  /** Null when there is no reminder or it is finished. */
  reminder?: ReminderView | null
  dueBucket?: DueBucket | null
}
/** A note that links to, or mentions, another one: the line, cut around `hit`. */
export interface Backlink {
  id: string
  title: string
  notebookId: string | null
  updatedAt: number
  before: string
  /** The link's or mention's text, without brackets. */
  hit: string
  after: string
}
export interface NoteVersion {
  /** For `versionText`, `versionChanges`, `restoreVersion` and `history`'s `before`. */
  version: string
  /** When its last edit was made (ms), as recorded: it can be missing, in the future or outside the calendar. */
  at: number | null
  /** The computer it was made on, if that is known. */
  device: string | null
  agent: string | null
  /** Where it was imported from (`applenotes`, `folder`). */
  import: string | null
  /** Lines against the next older version. */
  added: number
  removed: number
}
export interface DiffLine { kind: 'same' | 'added' | 'removed'; text: string }
/** Something of an import to look at: `message` about a note, or about a file that isn't one. */
export interface ImportIssue { noteTitle: string; message: string; noteId: string | null }
/** An open import. Its notes are `0..count`; those in the source's trash follow. */
export interface ImportScan {
  scanId: number
  count: number
  trashed: number
  rootName: string
  /** Inkdrop's, if it was asked. */
  version: string | null
  issues: ImportIssue[]
}
export interface ImportPreview {
  notes: number
  notebooks: number
  images: number
  recordings: number
  tags: number
  alreadyImported: number
  skippedLocked: number
  trashedAvailable: number
  possibleDuplicates: number
}
/** The same for every note of an import. `rootName` null: at the top level. */
export interface ImportOptions { rootName: string | null; keepDates: boolean; includeTrashed: boolean }
export type Imported =
  | { kind: 'created'; noteId: string; issues: ImportIssue[] }
  | { kind: 'alreadyImported' }
  | { kind: 'failed'; issue: ImportIssue }
export interface NoteWithBody { meta: NoteMeta; body: string; version: string }
/** UTF-16 offsets into the body before this batch; sorted, non-overlapping. */
export interface TextChange { from: number; to: number; insert: string }
/** What to do about the links to a note that was renamed. */
export type OnRename = 'ask' | 'always' | 'never'
/** What Update Links changed in one note, for its Undo. `title`: what its links say now. */
export interface LinkEdit { id: string; title: string; version: string; undo: TextChange[] }
/** How many notes link to the old title, or what "Always update" changed already. */
export interface Renamed { ask: number; edits: LinkEdit[] }
export interface MetaPatch {
  notebookId?: string | null
  tags?: string[]
  status?: Status | null
  pinned?: boolean
}
/** `personal` is set on top-level notebooks only; their children are Personal with them. */
export interface Notebook { id: string; name: string; children: Notebook[]; personal?: boolean }
/** Core's own serialization, hence snake_case. `keys` are oldest first. */
export interface LockStatus { set_up: boolean; unlocked: boolean; keys: { key_id: string; hint: string | null; unlocked: boolean; notes: number }[] }
export interface TagDef { name: string; color: string }
export interface NoteFilter {
  notebookId?: string | null
  tag?: string | null
  status?: Status | null
  trashed: boolean
}

export interface Device { id: string; name: string; lastSeen: number; thisDevice: boolean }
export interface SyncStatus { folder: string | null; server: string | null; user: string | null; locked: boolean; lastSync: number | null; error: string | null }
/** A recovery key to show, and the account it opens. */
export interface UnsavedKey { key: string; server: string; user: string }
export interface SyncReport { sent: number; received: number; skipped: number; stuck: string | null }

/** The device's date and time, as the core takes them. */
const now = () => {
  const [date, time] = localTime(new Date()).split('T')
  return { date, time }
}

export const api = {
  /** `notice` is given once, when a broken settings.json was set aside. */
  settingsGet: () => invoke<{ settings: Settings; notice: string | null }>('settings_get'),
  /** Writes only these keys; answers with the notice if a broken file was set aside first. */
  settingsSet: (patch: SettingsPatch) => invoke<string | null>('settings_set', { patch }),
  agentStatus: () => invoke<{ running: boolean }>('agent_status'),
  createNote: (notebookId?: string | null) => invoke<NoteMeta>('create_note', { notebookId: notebookId ?? null }),
  note: (id: string) => invoke<NoteWithBody>('note', { id }),
  applyEdit: (id: string, changes: TextChange[], base?: string) =>
    invoke<{ meta: NoteMeta; version: string; held: boolean }>('apply_edit', { id, changes, base: base ?? null }),
  setTitle: (id: string, title: string) => invoke<NoteMeta>('set_title', { id, title }),
  updateMeta: (id: string, patch: MetaPatch) => invoke<NoteMeta>('update_meta', { id, patch }),
  setReminder: (id: string, at: string, zone: string, repeat: Repeat, message: string | null) =>
    invoke<NoteMeta>('set_reminder', { id, at, zone, repeat, message }),
  clearReminder: (id: string) => invoke<NoteMeta>('clear_reminder', { id }),
  markReminderDone: (id: string, key: string) => invoke<NoteMeta>('mark_reminder_done', { id, key }),
  snoozeReminder: (id: string, until: number) => invoke<NoteMeta>('snooze_reminder', { id, until }),
  /** `remind` null leaves the choice as it is: a due-made reminder moves, a hand-set one stays. */
  setDue: (id: string, due: string | null, remind: boolean | null) => invoke<NoteMeta>('set_due', { id, due, remind }),
  trashNote: (id: string) => invoke<NoteMeta>('trash_note', { id }),
  restoreNote: (id: string) => invoke<NoteMeta>('restore_note', { id }),
  emptyTrash: () => invoke<number>('empty_trash'),
  listNotes: (filter: NoteFilter) => invoke<NoteSummary[]>('list_notes', { filter }),
  search: (query: string) => invoke<NoteSummary[]>('search', { query }),
  backlinks: (id: string) => invoke<Backlink[]>('backlinks', { id }),
  unlinkedMentions: (id: string) => invoke<Backlink[]>('unlinked_mentions', { id }),
  /** Makes `src`'s first mention of `target` a link; false when there is none to make. */
  linkMention: (src: string, target: string) => invoke<boolean>('link_mention', { src, target }),
  /** Newest first, a page at a time; `before` is the oldest version already shown. */
  history: (id: string, before: string | null = null) => invoke<NoteVersion[]>('history', { id, before }),
  versionText: (id: string, version: string) => invoke<string>('version_text', { id, version }),
  /** What changed in the note's text from `version` to now. */
  versionChanges: (id: string, version: string) => invoke<DiffLine[]>('version_changes', { id, version }),
  /** Writes the text at `version` back as a new edit. */
  restoreVersion: (id: string, version: string) => invoke<NoteMeta>('restore_version', { id, version }),
  /** The person has renamed `id` from `oldTitle`. Null: no link can hold the new title, so the old one still counts. */
  renamed: (id: string, oldTitle: string) => invoke<Renamed | null>('renamed', { id, oldTitle }),
  /** Every link to `oldTitle` gets the title `id` has now. */
  renameLinks: (id: string, oldTitle: string) => invoke<LinkEdit[]>('rename_links', { id, oldTitle }),
  /** The ids of the notes whose links are back. */
  undoRenameLinks: (edits: LinkEdit[]) => invoke<string[]>('undo_rename_links', { edits }),
  /** Follows the person to their other devices. */
  onRename: () => invoke<OnRename>('on_rename'),
  setOnRename: (on: OnRename) => invoke<void>('set_on_rename', { on }),
  setTemplate: (id: string, on: boolean) => invoke<NoteMeta>('set_template', { id, on }),
  newFromTemplate: (templateId: string, notebookId: string | null) => invoke<OpenedNote>('new_from_template', { templateId, title: null, notebookId, ...now() }),
  /** Today's note, made from the daily template if there is none yet. */
  dailyNote: (notebookId: string | null) => invoke<OpenedNote>('daily_note', { notebookId, ...now() }),
  /** As chosen, also when that note can't be used any more. */
  dailyTemplate: () => invoke<string | null>('daily_template'),
  setDailyTemplate: (id: string | null) => invoke<void>('set_daily_template', { id }),
  notebooks: () => invoke<Notebook[]>('notebooks'),
  createNotebook: (name: string, parent?: string | null) => invoke<string>('create_notebook', { name, parent: parent ?? null }),
  renameNotebook: (id: string, name: string) => invoke<void>('rename_notebook', { id, name }),
  moveNotebook: (id: string, parent: string | null) => invoke<void>('move_notebook', { id, parent }),
  deleteNotebook: (id: string) => invoke<void>('delete_notebook', { id }),
  tags: () => invoke<TagDef[]>('tags'),
  setTagColor: (name: string, color: string) => invoke<void>('set_tag_color', { name, color }),
  // The note travels as a header: a locked note's image is only ever written sealed.
  addImage: (noteId: string, bytes: Uint8Array) => invoke<string>('add_image', bytes, { headers: { 'note-id': noteId } }),
  setNotebookPersonal: (id: string, personal: boolean) => invoke<void>('set_notebook_personal', { id, personal }),
  agentsSeePersonal: () => invoke<boolean>('agents_see_personal'),
  setAgentsSeePersonal: (on: boolean) => invoke<void>('set_agents_see_personal', { on }),
  lockStatus: () => invoke<LockStatus>('lock_status'),
  /** Returns the new recovery key to show once, unless the sync vault's was given. */
  setUpLock: (password: string, hint: string | null, vaultRecoveryKey: string | null) => invoke<string | null>('set_up_lock', { password, hint, vaultRecoveryKey }),
  unlock: (password: string) => invoke<void>('unlock', { password }),
  unlockRecovery: (key: string) => invoke<void>('unlock_recovery', { key }),
  changeLockPassword: (old: string, next: string) => invoke<void>('change_lock_password', { old, new: next }),
  /** Use `saves.lockNow`, which sends the typing still held here first. */
  lockNow: () => invoke<void>('lock_now'),
  touchUnlocked: () => invoke<void>('touch_unlocked'),
  lockedAway: () => invoke<string[]>('locked_away'),
  lockNote: (id: string) => invoke<NoteMeta>('lock_note', { id }),
  removeLock: (id: string) => invoke<NoteMeta>('remove_lock', { id }),
  lockBlockers: () => invoke<string[]>('lock_blockers'),
  mergeLockKeys: (keep: string, gone: string) => invoke<number>('merge_lock_keys', { keep, gone }),
  quitReady: (lost: string | null) => invoke<void>('quit_ready', { lost }),
  /** Closing the window asks first while this is on. */
  recoveryKeyShown: (on: boolean) => invoke<void>('recovery_key_shown', { on }),
  syncStatus: () => invoke<SyncStatus>('sync_status'),
  saveStatus: () => invoke<string | null>('save_status'),
  vaultProblems: () => invoke<string[]>('vault_problems'),
  syncDevices: () => invoke<Device[]>('sync_devices'),
  syncForgetDevice: (id: string) => invoke<void>('sync_forget_device', { id }),
  exportMarkdown: (folder: string, mirror: boolean) => invoke<{ written: number; removed: number }>('export_markdown', { folder, mirror }),
  exportStatus: () => invoke<{ mirror: string | null }>('export_status'),
  exportStopMirror: () => invoke<void>('export_stop_mirror'),
  importFolder: (path: string) => invoke<ImportScan>('import_folder', { path }),
  importFiles: (paths: string[]) => invoke<ImportScan>('import_files', { paths }),
  /** The password goes no further than this call: keep it nowhere. */
  importInkdrop: (address: string, user: string, password: string) => invoke<ImportScan>('import_inkdrop', { address, user, password }),
  importPreview: (scanId: number) => invoke<ImportPreview>('import_preview', { scanId }),
  /** How many attachments a note has. */
  importAttachments: (scanId: number, index: number) => invoke<number>('import_attachments', { scanId, index }),
  /** Gets one image from Inkdrop. Empty, unless the vault can't keep it as it is (SVG, HEIC). */
  importImage: (scanId: number, index: number, attachment: number) => invoke<ArrayBuffer>('import_image', { scanId, index, attachment }),
  /** Writes one note. `images[n]` replaces attachment `n`. A rejection stops the import: the note wasn't made. */
  importOne: (scanId: number, index: number, options: ImportOptions, images: (Uint8Array | null)[]) => invoke<Imported>('import_one', { scanId, index, options, images }),
  /** The result as a note in the vault. */
  importLog: (created: number, issues: ImportIssue[]) => invoke<NoteMeta>('import_log', { created, issues }),
  importDrop: (scanId: number) => invoke<void>('import_drop', { scanId }),
  syncInspect: (folder: string) => invoke<boolean>('sync_inspect', { folder }),
  syncSetup: (folder: string, passphrase: string) => invoke<string>('sync_setup', { folder, passphrase }),
  syncUnlock: (folder: string, secret: string) => invoke<void>('sync_unlock', { folder, secret }),
  syncNow: () => invoke<SyncReport>('sync_now'),
  syncDisconnect: () => invoke<void>('sync_disconnect'),
  changePassphrase: (old: string, next: string) => invoke<void>('change_passphrase', { old, new: next }),
  serverSignIn: (url: string, user: string, password: string, setupCode: string | null) => invoke<string | null>('server_sign_in', { url, user, password, setupCode }),
  /** The recovery key of an account made here that the person hasn't said they saved. */
  unsavedRecoveryKey: () => invoke<UnsavedKey | null>('unsaved_recovery_key'),
  recoveryKeySaved: (key: string) => invoke<void>('recovery_key_saved', { key }),
  serverDevices: () => invoke<Device[]>('server_devices'),
  serverRevokeDevice: (id: string) => invoke<void>('server_revoke_device', { id }),
  serverChangePassword: (old: string, next: string, signOutOthers: boolean) => invoke<void>('server_change_password', { old, new: next, signOutOthers }),
  serverResetPassword: (url: string, user: string, recoveryKey: string, next: string, code: string | null) => invoke<void>('server_reset_password', { url, user, recoveryKey, new: next, code }),
}

/** The note was deleted for good, here or on another device. */
export const isGone = (e: unknown) => String(e).includes('not found: note')

/** A server account this computer can no longer use until the user signs in again. */
export const isSignedOut = (s: SyncStatus) => !!s.server && (s.locked || !!s.error?.includes('signed out of the server'))

/** A server account's status, worded as in the Mac app. */
export function serverLine(s: SyncStatus, now = Date.now()) {
  if (isSignedOut(s)) return 'Signed out — sign in again'
  if (/^Couldn't (read the note|remove the readable)/.test(s.error ?? '')) return s.error! // the round worked, but for that
  if (s.error) return `Sync failed · ${s.error}`
  const secs = (now - (s.lastSync ?? 0)) / 1000
  const when = !s.lastSync ? 'never' : secs < 60 ? 'just now' : secs < 3600 ? `${Math.floor(secs / 60)} min ago` : new Date(s.lastSync).toLocaleString()
  return `Synced ${when} · changes arrive instantly`
}
