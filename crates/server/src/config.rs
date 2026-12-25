//! Settings from `WAYMARK_*` environment variables.

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    /// Set: the server does its own HTTPS. Unset: plain HTTP behind a proxy.
    pub domain: Option<String>,
    pub port: u16,
    pub behind_proxy: bool,
    pub trusted_proxy: Option<IpAddr>,
    pub bind: IpAddr,
    pub max_file_mb: u64,
    pub quota_gb: Option<u64>,
}

/// An empty variable counts as unset (compose files pass those through).
fn set(get: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    get(name).filter(|v| !v.is_empty())
}

/// A value that doesn't parse is an error, never silently the default.
fn parsed<T: FromStr>(
    get: &impl Fn(&str) -> Option<String>,
    name: &str,
) -> Result<Option<T>, String> {
    set(get, name)
        .map(|v| {
            v.parse()
                .map_err(|_| format!("{name}: invalid value {v:?}"))
        })
        .transpose()
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Config::from_vars(|name| std::env::var(name).ok())
    }

    /// The one setting the admin commands need.
    pub fn data_dir_from(get: impl Fn(&str) -> Option<String>) -> PathBuf {
        set(&get, "WAYMARK_DATA_DIR")
            .unwrap_or_else(|| "/data".into())
            .into()
    }

    /// Said at startup: a setting that works but probably isn't what's meant.
    pub fn warning(&self) -> Option<&'static str> {
        (self.domain.is_none() && self.trusted_proxy.is_none()).then_some(
            "warning: WAYMARK_TRUSTED_PROXY is not set, so every client has the proxy's \
             address and one client's failed logins can lock out the others; set it to \
             the proxy's address",
        )
    }

    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let domain = set(&get, "WAYMARK_DOMAIN");
        let behind_proxy = match set(&get, "WAYMARK_BEHIND_PROXY").as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            Some(v) => return Err(format!("WAYMARK_BEHIND_PROXY: use 1 or 0, not {v:?}")),
        };
        if domain.is_none() && !behind_proxy {
            return Err("set WAYMARK_DOMAIN for HTTPS, or WAYMARK_BEHIND_PROXY=1 \
                        to serve plain HTTP behind a reverse proxy"
                .into());
        }
        let default_bind = if domain.is_none() {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        Ok(Config {
            data_dir: Config::data_dir_from(&get),
            port: parsed(&get, "WAYMARK_PORT")?.unwrap_or(8080),
            behind_proxy,
            trusted_proxy: parsed(&get, "WAYMARK_TRUSTED_PROXY")?,
            bind: parsed(&get, "WAYMARK_BIND")?.unwrap_or(default_bind.into()),
            max_file_mb: parsed(&get, "WAYMARK_MAX_FILE_MB")?.unwrap_or(512),
            quota_gb: parsed(&get, "WAYMARK_QUOTA_GB")?,
            domain,
        })
    }
}
