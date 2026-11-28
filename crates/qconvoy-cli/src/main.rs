//! The `qconvoy` command-line program.

#![forbid(unsafe_code)]

use std::process::ExitCode;

const USAGE: &str = "Usage: qconvoy [--help | --version]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("qconvoy {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("qconvoy: unknown argument: {other}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
