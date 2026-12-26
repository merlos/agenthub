use std::{ffi::OsString, path::PathBuf};

pub const USAGE: &str = "Usage: agenthub [--headless] [--config <path>] | --version | --help";

#[derive(Debug, PartialEq)]
pub enum Command {
    Desktop(Option<PathBuf>),
    Headless(Option<PathBuf>),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, &'static str> {
    let mut args = args.into_iter();
    let mut headless = false;
    let mut config = None;
    let mut informational = None;
    while let Some(arg) = args.next() {
        if arg == "--headless" && !headless {
            headless = true;
        } else if arg == "--config" && config.is_none() {
            let path = args.next().ok_or("--config requires a file path")?;
            if path.is_empty() || path.as_encoded_bytes().starts_with(b"-") {
                return Err("--config requires a file path (use ./ for paths beginning with '-')");
            }
            config = Some(PathBuf::from(path));
        } else if (arg == "--help" || arg == "-h") && informational.is_none() {
            informational = Some(Command::Help);
        } else if arg == "--version" && informational.is_none() {
            informational = Some(Command::Version);
        } else {
            return Err("Unknown or repeated argument");
        }
    }
    if let Some(command) = informational {
        if headless || config.is_some() {
            return Err("--help and --version cannot be combined with launch options");
        }
        return Ok(command);
    }
    Ok(if headless {
        Command::Headless(config)
    } else {
        Command::Desktop(config)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Result<Command, &'static str> {
        parse(values.iter().map(OsString::from))
    }

    #[test]
    fn accepts_launch_modes_and_both_option_orders() {
        assert_eq!(arguments(&[]), Ok(Command::Desktop(None)));
        assert_eq!(arguments(&["--headless"]), Ok(Command::Headless(None)));
        for path in ["./config.toml", "/some folder/config.toml"] {
            let selected = Some(PathBuf::from(path));
            assert_eq!(
                arguments(&["--config", path]),
                Ok(Command::Desktop(selected.clone()))
            );
            assert_eq!(
                arguments(&["--config", path, "--headless"]),
                Ok(Command::Headless(selected.clone()))
            );
            assert_eq!(
                arguments(&["--headless", "--config", path]),
                Ok(Command::Headless(selected))
            );
        }
    }

    #[test]
    fn accepts_information_and_rejects_invalid_combinations() {
        assert_eq!(arguments(&["--help"]), Ok(Command::Help));
        assert_eq!(arguments(&["-h"]), Ok(Command::Help));
        assert_eq!(arguments(&["--version"]), Ok(Command::Version));
        for args in [
            vec!["--config"],
            vec!["--config", ""],
            vec!["--config", "--headless"],
            vec!["--headless", "--headless"],
            vec!["--config", "a", "--config", "b"],
            vec!["--unknown"],
            vec!["file"],
            vec!["--help", "--version"],
            vec!["--help", "-h"],
            vec!["--version", "--headless"],
            vec!["--config", "a", "--help"],
        ] {
            assert!(arguments(&args).is_err(), "{args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_unicode_paths() {
        use std::os::unix::ffi::OsStringExt;
        let path = OsString::from_vec(b"./config-\xff.toml".to_vec());
        assert_eq!(
            parse([OsString::from("--config"), path.clone()]),
            Ok(Command::Desktop(Some(PathBuf::from(path.clone()))))
        );
        assert!(parse([path]).is_err());
    }
}
