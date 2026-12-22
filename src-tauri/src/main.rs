fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("agenthub {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    agenthub_lib::run();
}
