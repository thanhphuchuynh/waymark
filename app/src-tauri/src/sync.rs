//! Sync commands: the rules live in `waymark_runtime`.
use tauri::State;
use waymark_runtime::SyncStatus;

use crate::Rt;

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn sync_status(rt: State<Rt>) -> SyncStatus {
    rt.sync_status()
}

/// Whether `folder` already holds a Waymark vault (join it) or not (set one up).
#[tauri::command]
pub fn sync_inspect(rt: State<Rt>, folder: String) -> bool {
    rt.sync_inspect(&folder)
}

/// New sync vault in an empty folder. Returns the recovery key, to show once.
#[tauri::command(async)]
pub fn sync_setup(rt: State<Rt>, folder: String, passphrase: String) -> Res<String> {
    rt.sync_setup(&folder, &passphrase)
}

/// Joins an existing vault with its passphrase or recovery key.
#[tauri::command(async)]
pub fn sync_unlock(rt: State<Rt>, folder: String, secret: String) -> Res<()> {
    rt.sync_unlock(&folder, &secret)
}

#[tauri::command(async)]
pub fn sync_now(rt: State<Rt>) -> Res<waymark_core::SyncReport> {
    rt.sync_now()
}

/// Stops syncing on this device (a server target signs out). Local notes and the folder stay.
#[tauri::command(async)]
pub fn sync_disconnect(rt: State<Rt>) -> Res<()> {
    rt.sync_disconnect()
}

/// Re-wraps the master key: nothing is re-encrypted, other devices keep working.
#[tauri::command(async)]
pub fn change_passphrase(rt: State<Rt>, old: String, new: String) -> Res<()> {
    rt.change_passphrase(&old, &new)
}

/// Devices syncing through the folder, newest first.
#[tauri::command(async)]
pub fn sync_devices(rt: State<Rt>) -> Res<Vec<waymark_core::DeviceInfo>> {
    rt.sync_devices()
}

/// Removes another device's files from the sync folder.
#[tauri::command(async)]
pub fn sync_forget_device(rt: State<Rt>, id: String) -> Res<()> {
    rt.sync_forget_device(&id)
}

/// Signs in to a Waymark server. Returns the recovery key of an account made here until
/// `recovery_key_saved`: show it.
#[tauri::command(async)]
pub fn server_sign_in(
    rt: State<Rt>,
    url: String,
    user: String,
    password: String,
    setup_code: Option<String>,
) -> Res<Option<String>> {
    rt.server_sign_in(&url, &user, &password, setup_code.as_deref())
}

/// The recovery key of an account made here that nobody said they saved. Asked at launch.
#[tauri::command]
pub fn unsaved_recovery_key(rt: State<Rt>) -> Option<waymark_runtime::UnsavedKey> {
    rt.unsaved_recovery_key()
}

/// The person saved this recovery key: nothing of it stays here.
#[tauri::command(async)]
pub fn recovery_key_saved(rt: State<Rt>, key: String) {
    rt.recovery_key_saved(&key);
}

#[tauri::command(async)]
pub fn server_devices(rt: State<Rt>) -> Res<Vec<waymark_core::DeviceInfo>> {
    rt.server_devices()
}

#[tauri::command(async)]
pub fn server_revoke_device(rt: State<Rt>, id: String) -> Res<()> {
    rt.server_revoke_device(&id)
}

#[tauri::command(async)]
pub fn server_change_password(
    rt: State<Rt>,
    old: String,
    new: String,
    sign_out_others: bool,
) -> Res<()> {
    rt.server_change_password(&old, &new, sign_out_others)
}

#[tauri::command(async)]
pub fn server_reset_password(
    rt: State<Rt>,
    url: String,
    user: String,
    recovery_key: String,
    new: String,
    code: Option<String>,
) -> Res<()> {
    rt.server_reset_password(&url, &user, &recovery_key, &new, code.as_deref())
}
