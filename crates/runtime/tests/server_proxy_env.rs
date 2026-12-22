//! Its own test binary (own process): it sets proxy variables for the whole process.
use std::time::Duration;

use waymark_runtime::ServerClient;
use waymark_server::config::Config;

#[test]
fn plain_http_to_this_machine_ignores_proxy_variables() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap().to_string();
    let cfg = Config::from_vars(|k| match k {
        "WAYMARK_DATA_DIR" => Some(d.clone()),
        "WAYMARK_BEHIND_PROXY" => Some("1".into()),
        _ => None,
    })
    .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || rt.block_on(waymark_server::serve(listener, cfg)).unwrap());

    // SAFETY: the only test in this binary, set before any other thread reads the environment.
    unsafe {
        for v in [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ] {
            std::env::set_var(v, "http://127.0.0.1:9"); // nothing listens on the discard port
        }
        std::env::remove_var("NO_PROXY");
        std::env::remove_var("no_proxy");
    }
    // Not vacuous: ureq's default agent does go through the (dead) proxy.
    let default = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .new_agent();
    assert!(
        default
            .get(format!("{url}/v1/prelogin?user=alice"))
            .call()
            .is_err()
    );

    let (salt, _, _) = ServerClient::new(&url).prelogin("alice").unwrap();
    assert_eq!(salt.len(), 16);
}
