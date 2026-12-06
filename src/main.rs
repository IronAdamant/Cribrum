use cribrum::receipt::Receipt;
use std::env;
use std::fs;
use std::process;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        print_usage();
        process::exit(2);
    }
    match args[0].as_str() {
        "--help" | "-h" | "help" => print_usage(),
        "--version" | "-V" | "version" => println!("cribrum {VERSION}"),
        "receipt" => {
            args.remove(0);
            receipt_command(&args);
        }
        other => {
            eprintln!("unknown command: {other}");
            print_usage();
            process::exit(2);
        }
    }
}

fn receipt_command(args: &[String]) {
    if args.len() == 2 && args[0] == "check" {
        match check_receipt(&args[1]) {
            Ok(()) => {
                println!("OK  {}", args[1]);
            }
            Err(message) => {
                eprintln!("INVALID  {}\n  {message}", args[1]);
                process::exit(1);
            }
        }
        return;
    }
    eprintln!("usage: cribrum receipt check PATH");
    process::exit(2);
}

fn check_receipt(path: &str) -> Result<(), String> {
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    Receipt::from_json(&raw).map(|_| ()).map_err(|e| e.message)
}

fn print_usage() {
    println!(
        "\
cribrum {VERSION}

Usage:
  cribrum --version
  cribrum receipt check PATH

A context broker for Claude Code. See SPEC.md."
    );
}
