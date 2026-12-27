//! The first password as the server binary prints it: a generated one in one
//! marked line, whatever the log level, and nowhere else in the output; one from
//! `INITIAL_ADMIN_PASSWORD` never. The binary hashes with the real parameters.

use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

use axum::http::StatusCode;
use kalibri::first_run::MARKER;
use sqlx::PgPool;

use crate::common::{CLIENT, auth_app, try_login};

const ENV_PASSWORD: &str = "the initial passphrase from env";

/// `DATABASE_URL` of this test's own database (the base URL comes from the
/// environment the tests run in).
pub fn database_url(pool: &PgPool) -> String {
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL is set for the tests");
    let (server, _) = base.rsplit_once('/').unwrap();
    format!(
        "{server}/{}",
        pool.connect_options().get_database().unwrap()
    )
}

/// Starts `kalibri serve`, reads its output until a line contains `until`, then
/// stops it and returns everything it wrote (stdout and stderr).
fn run_server(pool: &PgPool, extra: &[(&str, &str)], until: &str) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kalibri"));
    command
        .arg("serve")
        .env_clear()
        .env("PUBLIC_URL", "http://localhost")
        .env("SECRET_KEY", crate::common::SECRET_KEY)
        .env("DATABASE_URL", database_url(pool))
        .env("BIND_ADDR", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in extra {
        command.env(name, value);
    }
    let mut child: Child = command.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let (lines, received) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let mut output = String::new();
    loop {
        let Ok(line) = received.recv_timeout(Duration::from_secs(60)) else {
            let _ = child.kill();
            let mut errors = String::new();
            let _ = stderr.read_to_string(&mut errors);
            panic!("no line with {until:?}; output:\n{output}\nstderr:\n{errors}");
        };
        let done = line.contains(until);
        output.push_str(&line);
        output.push('\n');
        if done {
            break;
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
    reader.join().unwrap();
    output.extend(received.try_iter().map(|line| line + "\n"));
    stderr.read_to_string(&mut output).unwrap();
    output
}

/// The password in the marked line (text or JSON format).
fn password_in(output: &str) -> String {
    let lines: Vec<&str> = output.lines().filter(|l| l.contains(MARKER)).collect();
    assert_eq!(lines.len(), 1, "exactly one marked line:\n{output}");
    let after = lines[0]
        .split("with the password ")
        .nth(1)
        .expect("the line names the password");
    let password = after.split(' ').next().unwrap().to_owned();
    assert_eq!(password.chars().count(), 20, "{}", lines[0]);
    password
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_generated_password_is_printed_exactly_once(pool: PgPool) {
    // Even at level `error` the line is printed (it bypasses the log filter).
    let first_output = run_server(
        &pool,
        &[("LOG_LEVEL", "error"), ("LOG_FORMAT", "json")],
        MARKER,
    );
    let password = password_in(&first_output);
    assert_eq!(
        first_output.matches(&password).count(),
        1,
        "the password appears only in the marked line:\n{first_output}"
    );
    let line = first_output.lines().find(|l| l.contains(MARKER)).unwrap();
    let json: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(json["level"], "WARN");

    // A restart: no password, no new admin, the first password still works;
    // the log says how to get a new one.
    let second_output = run_server(
        &pool,
        &[("LOG_LEVEL", "info"), ("LOG_FORMAT", "text")],
        "listening",
    );
    assert!(!second_output.contains(&password), "{second_output}");
    assert!(
        second_output.contains("kalibri admin reset-password"),
        "{second_output}"
    );
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users, 1);
    try_login(&auth_app(pool.clone()), "admin", &password, CLIENT)
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_password_from_the_environment_is_never_printed(pool: PgPool) {
    let output = run_server(
        &pool,
        &[
            ("LOG_LEVEL", "trace"),
            ("LOG_FORMAT", "json"),
            ("INITIAL_ADMIN_PASSWORD", ENV_PASSWORD),
            ("DEFAULT_LANGUAGE", "en"),
        ],
        "listening",
    );
    assert!(!output.contains(MARKER), "{output}");
    assert!(!output.contains(ENV_PASSWORD), "{output}");
    assert!(output.contains("INITIAL_ADMIN_PASSWORD"), "{output}");
    let language: String = sqlx::query_scalar("SELECT default_language FROM instance_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(language, "en");
    try_login(&auth_app(pool.clone()), "admin", ENV_PASSWORD, CLIENT)
        .await
        .assert(StatusCode::OK);
}
