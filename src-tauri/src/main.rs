mod cli;

fn main() {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Desktop(path)) => agenthub_lib::run(path),
        Ok(cli::Command::Version) => println!("agenthub {}", env!("CARGO_PKG_VERSION")),
        Ok(cli::Command::Help) => {
            println!("{}\n\n--config <path>  Load an existing TOML configuration file\n--headless       Run the gateway without the desktop interface", cli::USAGE)
        }
        Ok(cli::Command::Headless(path)) => {
            if let Err(error) = agenthub_lib::run_headless(path) {
                eprintln!("Agenthub: {error:#}");
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("{error}\n{}", cli::USAGE);
            std::process::exit(2);
        }
    }
}
