use std::process::Command;

#[test]
fn version_flag_prints_version_without_starting_the_app() {
    let output = Command::new(env!("CARGO_BIN_EXE_agenthub"))
        .arg("--version")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("failed to run agenthub");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("agenthub {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}
