use cribrum::hook::{self, Event};
use cribrum::receipt::Receipt;
use cribrum::store::Store;
use cribrum::time;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::process;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let Some(command) = args.first() else {
        print_usage();
        process::exit(2);
    };
    let rest = &args[1..];
    match command.as_str() {
        "--help" | "-h" | "help" if rest.is_empty() => print_usage(),
        "--version" | "-V" | "version" if rest.is_empty() => println!("cribrum {VERSION}"),
        "hook" if rest.is_empty() => hook_command(),
        "receipt" => receipt_command(rest),
        "settings" => settings_command(rest),
        _ => usage_error(&format!("unknown arguments: {}", args.join(" "))),
    }
}

fn usage_error(message: &str) -> ! {
    eprintln!("cribrum: {message}");
    print_usage();
    process::exit(2);
}

/// Exits 1 on failure, never 2: exit 2 would block a compaction.
fn hook_command() {
    let mut input = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut input) {
        eprintln!("cribrum hook: cannot read stdin: {e}");
        process::exit(1);
    }
    let result = Event::parse(&input, time::now_secs()).and_then(|event| {
        let store = Store::locate(event.value.str_at("cwd"));
        hook::run(&event, &store)
    });
    match result {
        Ok(out) => {
            if !out.is_empty() {
                println!("{out}");
            }
        }
        Err(message) => {
            eprintln!("cribrum hook: {message}");
            process::exit(1);
        }
    }
}

fn receipt_command(args: &[String]) {
    if args.len() == 2 && args[0] == "check" {
        match check_receipt(&args[1]) {
            Ok(()) => println!("OK  {}", args[1]),
            Err(message) => {
                eprintln!("INVALID  {}\n  {message}", args[1]);
                process::exit(1);
            }
        }
        return;
    }
    usage_error("usage: cribrum receipt check PATH");
}

fn check_receipt(path: &str) -> Result<(), String> {
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    Receipt::from_json(&raw).map(|_| ()).map_err(|e| e.message)
}

fn settings_command(args: &[String]) {
    let binary = match args {
        [] => match env::current_exe() {
            Ok(p) => p.display().to_string(),
            Err(e) => {
                eprintln!("cribrum: cannot find this binary's path: {e}; pass --binary PATH");
                process::exit(1);
            }
        },
        [flag, path] if flag == "--binary" && !path.is_empty() => path.clone(),
        _ => usage_error("usage: cribrum settings [--binary PATH]"),
    };
    print!("{}", hook::settings_json(&binary));
}

fn print_usage() {
    println!(
        "\
cribrum {VERSION}

Usage:
  cribrum hook                      run one Claude Code hook event (JSON on stdin)
  cribrum settings [--binary PATH]  print the hooks block for .claude/settings.json
  cribrum receipt check PATH        validate a cribrum.receipt.v1 file
  cribrum --version

A context broker for Claude Code. See SPEC.md."
    );
}
