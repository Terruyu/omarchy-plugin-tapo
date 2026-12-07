use std::io::Write;
use std::process::{Command, Stdio};

fn run_secret_tool(args: &[&str], secret: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("secret-tool");
    cmd.args(args)
        .stdin(if secret.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|_| "secret-tool is not installed (it comes with libsecret)".to_string())?;
    if let Some(s) = secret {
        let mut stdin = child.stdin.take().expect("stdin was piped");
        stdin
            .write_all(s.as_bytes())
            .map_err(|e| format!("cannot write to secret-tool: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("cannot run secret-tool: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "the keyring refused the request; is it locked?".to_string()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim_end_matches('\n')
        .to_string())
}

pub fn store(password: &str) -> Result<(), String> {
    run_secret_tool(
        &[
            "store",
            "--label=eld-tapo Tapo password",
            "service",
            "eld-tapo",
            "account",
            "tapo",
        ],
        Some(password),
    )?;
    Ok(())
}

pub fn lookup() -> Result<Option<String>, String> {
    let found = run_secret_tool(
        &["lookup", "service", "eld-tapo", "account", "tapo"],
        None,
    )?;
    Ok(if found.is_empty() {
        None
    } else {
        Some(found)
    })
}

pub fn clear() -> Result<(), String> {
    run_secret_tool(&["clear", "service", "eld-tapo", "account", "tapo"], None)?;
    Ok(())
}

pub fn tool_present() -> bool {
    Command::new("secret-tool")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
