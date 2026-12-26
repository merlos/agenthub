use std::process::Command;

fn command(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agenthub"));
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    command
}

#[test]
fn help_describes_config_without_startup_and_invalid_arguments_exit_two() {
    let home = tempfile::tempdir().unwrap();
    let output = command(home.path()).arg("--help").output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("--config <path>"));
    for args in [
        vec!["--config"],
        vec!["--config", "--headless"],
        vec!["--headless", "--headless"],
        vec!["--unknown"],
        vec!["--help", "--config", "work.toml"],
    ] {
        let output = command(home.path()).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("Usage:"));
    }
    assert!(!home.path().join(".agenthub").exists());
}

#[test]
fn explicit_missing_and_invalid_configs_fail_without_creating_default_storage() {
    let home = tempfile::tempdir().unwrap();
    for contents in [
        None,
        Some("private-content\n[broken\n"),
        Some("[server]\nbind = '0.0.0.0'\n"),
    ] {
        let path = home.path().join("selected.toml");
        if let Some(contents) = contents {
            std::fs::write(&path, contents).unwrap();
        }
        let output = command(home.path())
            .args(["--headless", "--config"])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("selected.toml"));
        assert!(!error.contains("private-content"));
        assert!(!home.path().join(".agenthub").exists());
        assert!(!home.path().join("config/agenthub/config.toml").exists());
    }
}

#[cfg(unix)]
#[test]
fn relative_config_selects_a_profile_relative_to_the_file_and_keeps_identity() {
    let home = tempfile::tempdir().unwrap();
    let directory = home.path().join("settings");
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("work.toml");
    std::fs::write(&path, "[storage]\ndata_directory = '../work data'\n").unwrap();
    let data = home.path().join("work data");
    let mut identity = None;
    for _ in 0..2 {
        let output = command(home.path())
            .current_dir(home.path())
            .args(["--config", "settings/work.toml", "--headless"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("No enabled applications"));
        assert!(data.join("agenthub.db").exists());
        let current = std::fs::read_to_string(data.join(".profile-id")).unwrap();
        assert_ne!(current.trim(), "default");
        if let Some(previous) = &identity {
            assert_eq!(&current, previous);
        }
        identity = Some(current);
    }
    assert!(!home.path().join(".agenthub").exists());
    assert!(!home.path().join("config/agenthub/config.toml").exists());
}
