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

/// Stops syncing on this device. Local notes and the folder are left as they are.
#[tauri::command]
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
