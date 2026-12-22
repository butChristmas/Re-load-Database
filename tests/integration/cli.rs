use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_CLI_FILE_ID: AtomicU64 = AtomicU64::new(0);

fn run(arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_re-load-database"))
        .args(arguments)
        .output()
        .unwrap()
}

fn run_with_secrets(
    arguments: &[&str],
    password: Option<&str>,
    api_token: Option<&str>,
) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_re-load-database"));
    command.args(arguments);
    command
        .env_remove("RELOAD_DB_PASSWORD")
        .env_remove("RELOAD_DB_API_TOKEN");
    if let Some(password) = password {
        command.env("RELOAD_DB_PASSWORD", password);
    }
    if let Some(api_token) = api_token {
        command.env("RELOAD_DB_API_TOKEN", api_token);
    }
    command.output().unwrap()
}

fn absent_database_path() -> std::path::PathBuf {
    let id = NEXT_CLI_FILE_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "re-load-cli-missing-secret-{}-{id}.db",
        std::process::id()
    ))
}

#[test]
fn displays_help_and_version_without_opening_a_database() {
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("passphrase"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("(Beta)"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("re-load-database backup"));

    let version = run(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout),
        format!("re-load-database {} (Beta)\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn rejects_extra_arguments() {
    let output = run(&["--help", "--version"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn serve_fails_closed_when_password_is_missing_without_opening_or_leaking() {
    let path = absent_database_path();
    let secret_token = "synthetic-api-token-that-must-not-be-printed";
    let output = run_with_secrets(&["serve", path.to_str().unwrap()], None, Some(secret_token));

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("RELOAD_DB_PASSWORD"));
    assert!(!stderr.contains(secret_token));
    assert!(!path.exists());
}

#[test]
fn serve_fails_closed_when_api_token_is_missing_without_opening_or_leaking() {
    let path = absent_database_path();
    let secret_password = "synthetic password that must not be printed";
    let output = run_with_secrets(
        &["serve", path.to_str().unwrap()],
        Some(secret_password),
        None,
    );

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("RELOAD_DB_API_TOKEN"));
    assert!(!stderr.contains(secret_password));
    assert!(!path.exists());
}
