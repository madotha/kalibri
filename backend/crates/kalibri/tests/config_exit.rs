//! A bad configuration must list every problem at once and exit non-zero.

use std::process::Command;

#[test]
fn bad_config_lists_all_problems_and_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .env_clear()
        .env("PUBLIC_URL", "ftp://example.org")
        .env("BIND_ADDR", "not-an-address")
        .env("TRUSTED_PROXIES", "banana")
        .env("LOG_LEVEL", "loud")
        .env("LOG_FORMAT", "xml")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for variable in [
        "PUBLIC_URL",
        "BIND_ADDR",
        "TRUSTED_PROXIES",
        "LOG_LEVEL",
        "LOG_FORMAT",
    ] {
        assert!(stderr.contains(variable), "{variable} missing in: {stderr}");
    }
}

#[test]
fn healthcheck_fails_when_nothing_listens() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .arg("healthcheck")
        .env_clear()
        .env("BIND_ADDR", "127.0.0.1:1")
        .output()
        .unwrap();
    assert!(!output.status.success());
}
