mod cli;
mod workflows;

/// The CLI, hermetic: it ignores the preferences of whoever runs the tests (`--no-user-prefs`).
fn filmcraft_command() -> std::process::Command {
    let mut c = user_prefs_command();
    c.arg("--no-user-prefs");
    c
}

/// The CLI as an agent starts it: the data directory's preferences.json applies.
fn user_prefs_command() -> std::process::Command {
    let executable = std::env::var_os("NEXTEST_BIN_EXE_filmcraft_cli").unwrap_or_else(|| env!("CARGO_BIN_EXE_filmcraft-cli").into());
    std::process::Command::new(executable)
}

#[test]
fn cli_executable_is_resolved() {
    assert!(std::path::Path::new(filmcraft_command().get_program()).is_file());
}
