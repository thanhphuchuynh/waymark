use std::process::ExitCode;

use waymark_server::config::Config;
use waymark_server::db::{Db, Error};

const USAGE: &str = "usage: waymark-server [serve | add-user <name> | list-users \
| remove-user <name> --yes | reset-login <name> | revoke-devices <name>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run(&args).unwrap_or_else(|e| {
        eprintln!("waymark-server: {e}");
        ExitCode::FAILURE
    })
}

fn run(args: &[&str]) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let open = || -> Result<Db, Box<dyn std::error::Error>> {
        let dir = Config::data_dir_from(|name| std::env::var(name).ok());
        Ok(Db::open(&dir)?)
    };
    match *args {
        [] | ["serve"] => {
            let cfg = Config::from_env()?;
            tokio::runtime::Runtime::new()?.block_on(async {
                if let Some(domain) = cfg.domain.clone() {
                    let https = tokio::net::TcpListener::bind((cfg.bind, 443)).await?;
                    let http = tokio::net::TcpListener::bind((cfg.bind, 80)).await?;
                    eprintln!("waymark-server: serving https://{domain} (ports 443 and 80)");
                    return waymark_server::tls::serve(https, http, cfg).await;
                }
                if let Some(w) = cfg.warning() {
                    eprintln!("waymark-server: {w}");
                }
                let addr = std::net::SocketAddr::new(cfg.bind, cfg.port);
                let listener = tokio::net::TcpListener::bind(addr).await?;
                eprintln!("waymark-server: listening on http://{addr} (behind a proxy)");
                waymark_server::serve(listener, cfg).await
            })?;
        }
        ["add-user", name] => {
            let code = open()?.add_user(name)?;
            println!("Added {name}. Setup code (shown once, valid 7 days): {code}");
        }
        ["list-users"] => {
            println!("name\tcreated (unix)\tdevices\tpassword set");
            for u in open()?.list_users()? {
                let set_up = if u.set_up { "yes" } else { "no" };
                println!("{}\t{}\t{}\t{set_up}", u.name, u.created_at, u.devices);
            }
        }
        ["remove-user", name] => {
            let db = open()?;
            let user = db.list_users()?.into_iter().find(|u| u.name == name);
            let user = user.ok_or(Error::NoUser)?;
            println!(
                "This would delete user {name}, {} device(s) and all files in {}.\n\
                 Run again with --yes to delete.",
                user.devices,
                db.user_dir(user.id).display()
            );
            return Ok(ExitCode::FAILURE);
        }
        ["remove-user", name, "--yes"] => {
            open()?.remove_user(name)?;
            println!("Removed {name}.");
        }
        ["reset-login", name] => {
            let code = open()?.reset_login(name)?;
            println!("New setup code for {name} (shown once, valid 7 days): {code}");
        }
        ["revoke-devices", name] => {
            let n = open()?.revoke_devices(name)?;
            println!("Signed out {n} device(s) of {name}.");
        }
        _ => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    }
    Ok(ExitCode::SUCCESS)
}
