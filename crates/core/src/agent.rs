//! How the app and `waymark-mcp` share one vault without both writing it:
//! the app holds `vault.lock` and serves agent tool calls on loopback; when the app
//! isn't running, `waymark-mcp` takes the lock and opens the vault itself.
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Error, Result};

/// The desktop app's vault folder (Tauri's app data dir for `app.waymark.desktop`, plus `vault`).
/// On iPhone: `Application Support/Waymark/vault` in the app's container.
pub fn default_data_dir() -> std::path::PathBuf {
    use std::path::PathBuf;
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "ios") {
        return home().join("Library/Application Support/Waymark/vault");
    }
    let base = if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
    };
    base.join("app.waymark.desktop").join("vault")
}

/// Exclusive lock on the vault folder; released when the returned file is dropped.
pub fn lock_vault(dir: &Path) -> Result<File> {
    std::fs::create_dir_all(dir)?;
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("vault.lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(_) => Err(Error::Locked(
            "the vault is in use by another Waymark process".into(),
        )),
    }
}

/// Like `lock_vault`, retrying for up to `wait`.
pub fn lock_vault_waiting(dir: &Path, wait: Duration) -> Result<File> {
    let until = std::time::Instant::now() + wait;
    loop {
        match lock_vault(dir) {
            Err(e) if std::time::Instant::now() >= until => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
            ok => return ok,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
}

const ENDPOINT_FILE: &str = "app-endpoint.json";

/// Starts the app's agent endpoint on 127.0.0.1 and records it for `waymark-mcp`.
/// `handle(agent, tool, args)` runs each call (with the vault locked by the caller's own means).
/// `agent` is the name the MCP client gave; older `waymark-mcp` binaries send none ("").
pub fn serve(
    dir: &Path,
    handle: impl Fn(&str, &str, &Value) -> Result<String> + Send + Sync + 'static,
) -> Result<Endpoint> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let ep = Endpoint {
        port: listener.local_addr()?.port(),
        token: {
            let mut b = [0u8; 32];
            getrandom::fill(&mut b).map_err(|e| Error::Invalid(e.to_string()))?;
            b.iter().map(|x| format!("{x:02x}")).collect()
        },
    };
    let path = dir.join(ENDPOINT_FILE);
    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&path)?
        .write_all(&serde_json::to_vec(&ep).expect("json"))?;
    let token = ep.token.clone();
    let handle = std::sync::Arc::new(handle);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (token, handle) = (token.clone(), handle.clone());
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
                const MAX_LINE: u64 = 1 << 20;
                let mut reader = BufReader::new(&stream).take(MAX_LINE + 1);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    return;
                }
                if line.len() as u64 > MAX_LINE {
                    let _ = writeln!(&stream, "{}", json!({ "err": "request too long" }));
                    return;
                }
                let req: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                let given = req["token"].as_str().unwrap_or("").as_bytes();
                // Constant-time compare: response timing doesn't reveal how much of a guess was right.
                let ok = given.len() == token.len()
                    && given
                        .iter()
                        .zip(token.as_bytes())
                        .fold(0u8, |d, (a, b)| d | (a ^ b))
                        == 0;
                let reply = if !ok {
                    json!({ "err": "bad token" })
                } else {
                    match handle(
                        req["agent"].as_str().unwrap_or(""),
                        req["tool"].as_str().unwrap_or(""),
                        &req["args"],
                    ) {
                        Ok(s) => json!({ "ok": s }),
                        Err(e) => json!({ "err": e.to_string() }),
                    }
                };
                let _ = writeln!(&stream, "{reply}");
            });
        }
    });
    Ok(ep)
}

/// Sends one tool call to the running app. `Err(io)` means no app is listening (fall back to direct access).
pub fn call_app(
    dir: &Path,
    agent: &str,
    tool: &str,
    args: &Value,
) -> std::io::Result<std::result::Result<String, String>> {
    let ep: Endpoint = serde_json::from_slice(&std::fs::read(dir.join(ENDPOINT_FILE))?)
        .map_err(std::io::Error::other)?;
    let stream = TcpStream::connect_timeout(
        &([127, 0, 0, 1], ep.port).into(),
        Duration::from_millis(500),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    writeln!(
        &stream,
        "{}",
        json!({ "token": ep.token, "agent": agent, "tool": tool, "args": args })
    )?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let v: Value = serde_json::from_str(&line).map_err(std::io::Error::other)?;
    Ok(match (v["ok"].as_str(), v["err"].as_str()) {
        (Some(ok), _) => Ok(ok.to_string()),
        (_, Some(e)) => Err(e.to_string()),
        _ => Err("malformed reply from the app".into()),
    })
}
