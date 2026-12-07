
use std::io::{BufRead, Read};

mod color;
mod commands;
mod config;
mod device;
mod keyring;
mod paths;
mod state;

fn read_stdin_args() -> Result<Vec<String>, String> {
    // One line only: the panel writes it and keeps the pipe open, so reading
    // to EOF would block until the watchdog kills the run.
    let mut line = String::new();
    let n = std::io::stdin().lock().take(65537)
        .read_line(&mut line)
        .map_err(|e| format!("cannot read stdin: {e}"))?;
    if n == 0 {
        return Err("--args-stdin wants one line holding a JSON list of strings".to_string());
    }
    if n > 65536 {
        return Err("--args-stdin line too long".to_string());
    }
    let args: Vec<String> =
        serde_json::from_str(&line).map_err(|_| "--args-stdin wants one JSON list of strings".to_string())?;
    if args.is_empty() || args.len() > 600 || args.iter().any(|a| a.len() > 1024) {
        return Err("--args-stdin wants 1-600 arguments of at most 1024 characters".to_string());
    }
    Ok(args)
}

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("cannot start the async runtime");
    let code = runtime.block_on(async {
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(|s| s.as_str()) == Some("--args-stdin") {
            args = match read_stdin_args() {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("eld-tapo: {e}");
                    return 2;
                }
            };
        }
        let notify = args.first().map(|s| s == "--notify").unwrap_or(false);
        if notify {
            args.remove(0);
        }
        commands::dispatch(args, notify).await
    });
    std::process::exit(code);
}
