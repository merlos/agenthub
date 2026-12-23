fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => agenthub_lib::run(),
        [arg] if arg == "--version" => println!("agenthub {}", env!("CARGO_PKG_VERSION")),
        [arg] if arg == "--help" || arg == "-h" => {
            println!("Usage: agenthub [--headless | --version | --help]")
        }
        [arg] if arg == "--headless" => {
            if let Err(error) = agenthub_lib::run_headless() {
                eprintln!("Agenthub: {error:#}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("Usage: agenthub [--headless | --version | --help]");
            std::process::exit(2);
        }
    }
}
