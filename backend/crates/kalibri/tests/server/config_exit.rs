//! A bad configuration must list every problem at once and exit non-zero.

use std::process::Command;

#[test]
fn bad_config_lists_all_problems_and_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .env_clear()
        .env("PUBLIC_URL", "ftp://example.org")
        .env("DATABASE_URL", "mysql://db")
        .env("BIND_ADDR", "not-an-address")
        .env("TRUSTED_PROXIES", "banana")
        .env("LOG_LEVEL", "loud")
        .env("LOG_FORMAT", "xml")
        .env("STATIC_DIR", "/nonexistent-kalibri-build")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for variable in [
        "PUBLIC_URL",
        "DATABASE_URL",
        "BIND_ADDR",
        "TRUSTED_PROXIES",
        "LOG_LEVEL",
        "LOG_FORMAT",
        "STATIC_DIR",
    ] {
        assert!(stderr.contains(variable), "{variable} missing in: {stderr}");
    }
}

#[test]
fn healthcheck_fails_when_nothing_listens() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .arg("healthcheck")
        .env_clear()
        .env("DATABASE_URL", "postgres://unused@localhost/unused")
        .env("BIND_ADDR", "127.0.0.1:1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unhealthy"), "{stderr}");
}
