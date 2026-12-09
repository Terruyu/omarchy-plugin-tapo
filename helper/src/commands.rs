use serde_json::{json, Value};
use std::io::{BufRead, Read};
use std::process::{Command, Stdio};

use tapo::{ApiClient, DeviceType};

use crate::color::{parse_color, ColorSpec};
use crate::config::{Config, DeviceEntry};
use crate::device::{classify, connect};
use crate::keyring;
use crate::state;

struct Lock;

impl Lock {
    fn acquire() -> Result<Lock, String> {
        let path = crate::paths::lock_path();
        std::fs::create_dir_all(crate::paths::state_dir())
            .map_err(|e| format!("cannot create state dir: {e}"))?;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => Ok(Lock),
            Err(_) => {
                // Wait for the other run instead of failing: the panel polls
                // on a timer, so a command landing during a poll must queue.
                let mut waited = 0u64;
                loop {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .map(|e| e.as_secs() > 30)
                        .unwrap_or(false);
                    if stale {
                        let _ = std::fs::remove_file(&path);
                        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                            Ok(_) => return Ok(Lock),
                            Err(_) => {}
                        }
                    }
                    if waited >= 20000 {
                        return Err("another eld-tapo run is in progress".to_string());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    waited += 200;
                }
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(crate::paths::lock_path());
    }
}

fn credentials(cfg: &Config) -> Result<(String, String), String> {
    if cfg.email.is_empty() {
        return Err("not set up yet: run `eld-tapo setup`".to_string());
    }
    let password = if cfg.key_store == "keyring" {
        keyring::lookup()?.ok_or_else(|| "no Tapo password in the keyring".to_string())?
    } else if cfg.key_store == "file" {
        if cfg.password.is_empty() {
            return Err("no Tapo password in the config file".to_string());
        }
        cfg.password.clone()
    } else {
        return Err("not set up yet: run `eld-tapo setup`".to_string());
    };
    Ok((cfg.email.clone(), password))
}

fn strip_dashdash(args: &[String]) -> Vec<String> {
    args.iter()
        .skip_while(|a| a.as_str() == "--")
        .cloned()
        .collect()
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if a == "--" {
            skip = true;
            continue;
        }
        if !skip && a.starts_with('-') {
            continue;
        }
        skip = true;
        out.push(a.clone());
    }
    out
}

fn opt_value(args: &[String], name: &str, default: &str) -> String {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == name {
            return iter.next().cloned().unwrap_or_else(|| default.to_string());
        }
    }
    default.to_string()
}

fn resolve(cfg: &Config, st: &Value, target: &str) -> Result<Vec<String>, String> {
    let wanted = target.trim();
    let devices = st
        .get("devices")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let ids: Vec<String> = devices
        .iter()
        .filter_map(|d| d.get("id").and_then(|v| v.as_str()).map(String::from))
        .collect();
    if wanted.eq_ignore_ascii_case("all") {
        let visible: Vec<String> = devices
            .iter()
            .filter(|d| d.get("hidden").and_then(|v| v.as_bool()) != Some(true))
            .filter_map(|d| d.get("id").and_then(|v| v.as_str()).map(String::from))
            .collect();
        if visible.is_empty() {
            return Err("no devices found".to_string());
        }
        return Ok(visible);
    }
    if let Some(id) = wanted.strip_prefix("id:") {
        if ids.iter().any(|i| i.as_str() == id) {
            return Ok(vec![id.to_string()]);
        }
        return Err("that device is no longer listed".to_string());
    }
    if let Some(name) = wanted.strip_prefix("group:") {
        return match cfg.groups.get(name) {
            Some(members) => Ok(members.clone()),
            None => Err("that group no longer exists".to_string()),
        };
    }
    if ids.iter().any(|i| i.as_str() == wanted) {
        return Ok(vec![wanted.to_string()]);
    }
    for (name, members) in &cfg.groups {
        if name.eq_ignore_ascii_case(wanted) {
            return Ok(members.clone());
        }
    }
    let names: Vec<(&str, &str)> = devices
        .iter()
        .filter_map(|d| {
            Some((
                d.get("name").and_then(|v| v.as_str())?,
                d.get("id").and_then(|v| v.as_str())?,
            ))
        })
        .collect();
    let exact: Vec<&str> = names
        .iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case(wanted))
        .map(|(_, id)| *id)
        .collect();
    if exact.len() == 1 {
        return Ok(vec![exact[0].to_string()]);
    }
    let partial: Vec<&str> = names
        .iter()
        .filter(|(n, _)| n.to_lowercase().contains(&wanted.to_lowercase()))
        .map(|(_, id)| *id)
        .collect();
    if partial.len() == 1 {
        return Ok(vec![partial[0].to_string()]);
    }
    if exact.is_empty() && partial.is_empty() {
        Err(format!("no device or group called {wanted:?}"))
    } else {
        Err(format!("{wanted:?} matches several devices"))
    }
}

async fn collect_devices(cfg: &Config, only: Option<&str>) -> Result<Vec<Value>, String> {
    let (email, password) = credentials(cfg)?;
    let mut devices = Vec::new();
    for entry in &cfg.devices {
        if let Some(id) = only {
            if entry.id != id {
                if let Some(prev) = state::read().get("devices").and_then(|v| v.as_array()).and_then(|arr| {
                    arr.iter().find(|d| d.get("id").and_then(|v| v.as_str()) == Some(id)).cloned()
                }) {
                    devices.push(prev);
                }
                continue;
            }
        }
        match connect(&email, &password, entry).await {
            Ok(control) => match control.info_json().await {
                Ok(info) => devices.push(state::device_view(cfg, entry, Some(&info), true)),
                Err(e) => {
                    devices.push(state::device_view(cfg, entry, None, false));
                    eprintln!("eld-tapo: {} ({}) at {}: {e}", entry.model, entry.id, entry.ip);
                }
            },
            Err(e) => {
                devices.push(state::device_view(cfg, entry, None, false));
                eprintln!("eld-tapo: {} ({}) at {}: {e}", entry.model, entry.id, entry.ip);
            }
        }
    }
    Ok(devices)
}

async fn refresh(cfg: &Config, only: Option<&str>) -> Result<Value, String> {
    let devices = collect_devices(cfg, only).await?;
    let _lock = Lock::acquire()?;
    let error = state::read().get("error").cloned().unwrap_or(Value::Null);
    let composed = state::compose(cfg, devices, error);
    state::write(&composed)?;
    Ok(composed)
}

async fn reapply(cfg: &Config, ids: &[String]) -> Result<Value, String> {
    let mut st = state::read();
    for id in ids {
        if let Some(entry) = cfg.device(id) {
            let (email, password) = credentials(cfg)?;
            match connect(&email, &password, entry).await {
                Ok(control) => match control.info_json().await {
                    Ok(info) => {
                        let view = state::device_view(cfg, entry, Some(&info), true);
                        upsert_device(&mut st, view);
                    }
                    Err(_) => {
                        mark_offline(&mut st, id);
                    }
                },
                Err(_) => mark_offline(&mut st, id),
            }
        }
    }
    let devices = st.get("devices").cloned().unwrap_or_else(|| json!([]));
    let devices = devices.as_array().cloned().unwrap_or_default();
    let error = st.get("error").cloned().unwrap_or(Value::Null);
    let composed = state::compose(cfg, devices, error);
    state::write(&composed)?;
    Ok(composed)
}

fn upsert_device(st: &mut Value, view: Value) {
    let id = view.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let arr = st
        .as_object_mut()
        .and_then(|o| o.get_mut("devices"))
        .and_then(|v| v.as_array_mut());
    if let Some(arr) = arr {
        if let Some(pos) = arr.iter().position(|d| d.get("id").and_then(|v| v.as_str()) == Some(id)) {
            arr[pos] = view;
        } else {
            arr.push(view);
        }
    }
}

fn mark_offline(st: &mut Value, id: &str) {
    if let Some(arr) = st
        .as_object_mut()
        .and_then(|o| o.get_mut("devices"))
        .and_then(|v| v.as_array_mut())
    {
        for d in arr.iter_mut() {
            if d.get("id").and_then(|v| v.as_str()) == Some(id) {
                d["online"] = json!(false);
                d["power"] = Value::Null;
            }
        }
    }
}

fn notify_send(message: &str) {
    let _ = Command::new("notify-send")
        .args(["eld-tapo", message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn read_stdin_line(limit: usize) -> Result<String, String> {
    let mut buf = String::new();
    std::io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_to_string(&mut buf)
        .map_err(|e| format!("cannot read stdin: {e}"))?;
    if buf.len() > limit {
        return Err("stdin line too long".to_string());
    }
    Ok(buf.trim_end_matches('\n').to_string())
}

fn save_credentials(cfg: &mut Config, email: &str, password: &str, allow_file: bool) -> Result<&'static str, String> {
    if email.trim().is_empty() || password.is_empty() {
        return Err("the Tapo account email and password must not be empty".to_string());
    }
    cfg.email = email.trim().to_string();
    match keyring::store(password) {
        Ok(()) => {
            cfg.key_store = "keyring".to_string();
            cfg.password.clear();
            Ok("keyring")
        }
        Err(e) => {
            if !allow_file {
                return Err(format!(
                    "the keyring did not store the password ({e}); nothing was written to disk. \
                     Rerun with --allow-file to store it in the config file instead (mode 0600)"
                ));
            }
            cfg.key_store = "file".to_string();
            cfg.password = password.to_string();
            Ok("file")
        }
    }
}

fn stty(arg: &str) -> Result<String, String> {
    let out = Command::new("stty")
        .arg(arg)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run stty: {e}"))?;
    if !out.status.success() {
        return Err(format!("stty {arg} failed"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn cmd_setup(_args: &[String]) -> Result<(), String> {
    use std::io::Write;
    let mut email = String::new();
    let mut password = String::new();
    {
        let mut stdin = std::io::stdin().lock();
        eprint!("Tapo account email: ");
        std::io::stderr().flush().ok();
        if stdin.read_line(&mut email).map_err(|e| format!("cannot read stdin: {e}"))? == 0 {
            return Err("no email given on stdin".to_string());
        }
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() {
            // Interactive terminal: read and save its state, suppress echo, and
            // only then prompt. Any failure here is fatal: the password must
            // never be read with echo unverified.
            let saved = stty("-g").map_err(|e| format!("cannot read terminal state: {e}"))?;
            if let Err(e) = stty("-echo") {
                let _ = stty(&saved);
                return Err(format!("cannot disable terminal echo: {e}; password not read"));
            }
            eprint!("Tapo password: ");
            std::io::stderr().flush().ok();
            let read = stdin.read_line(&mut password);
            let _ = stty(&saved);
            eprintln!();
            if read.map_err(|e| format!("cannot read stdin: {e}"))? == 0 {
                return Err("no password given on stdin".to_string());
            }
        } else {
            // Piped stdin: no terminal, nothing to hide.
            eprint!("Tapo password: ");
            std::io::stderr().flush().ok();
            if stdin.read_line(&mut password).map_err(|e| format!("cannot read stdin: {e}"))? == 0 {
                return Err("no password given on stdin".to_string());
            }
            eprintln!();
        }
    }
    let mut cfg = Config::load();
    let allow_file = _args.iter().any(|a| a == "--allow-file");
    let store = save_credentials(&mut cfg, &email, password.trim_end_matches('\n'), allow_file)?;
    cfg.save()?;
    let st = refresh(&cfg, None).await?;
    let count = st
        .get("devices")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    println!(
        "{}",
        json!({"devices": count, "keyStore": store, "email": cfg.email})
    );
    Ok(())
}

async fn cmd_setup_save(_args: &[String]) -> Result<(), String> {
    let line = read_stdin_line(65536)?;
    let (email, password) = if line.trim_start().starts_with('{') {
        let v: Value = serde_json::from_str(&line).map_err(|e| format!("bad JSON on stdin: {e}"))?;
        (
            v.get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            v.get("password")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        )
    } else {
        let mut parts = line.trim_end_matches('\n').splitn(2, '\n');
        (
            parts.next().unwrap_or("").to_string(),
            parts.next().unwrap_or("").to_string(),
        )
    };
    let mut cfg = Config::load();
    let allow_file = _args.iter().any(|a| a == "--allow-file");
    let store = save_credentials(&mut cfg, &email, &password, allow_file)?;
    cfg.save()?;
    let st = refresh(&cfg, None).await?;
    let count = st
        .get("devices")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    println!("{}", json!({"devices": count, "keyStore": store}));
    Ok(())
}

async fn cmd_forget_key(_args: &[String]) -> Result<(), String> {
    let mut cfg = Config::load();
    if cfg.key_store == "keyring" {
        keyring::clear()?;
    }
    cfg.key_store.clear();
    cfg.password.clear();
    cfg.email.clear();
    cfg.save()?;
    let st = state::compose(&cfg, vec![], Value::Null);
    state::write(&st)?;
    Ok(())
}


fn ipv4_broadcast(ip: u32, prefix: u8) -> String {
    let mask: u32 = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let bcast = (ip & mask) | (!mask);
    format!("{}.{}.{}.{}", (bcast >> 24) & 0xff, (bcast >> 16) & 0xff, (bcast >> 8) & 0xff, bcast & 0xff)
}

fn local_broadcast() -> Option<String> {
    let out = Command::new("ip")
        .args(["-4", "-o", "-f", "inet", "addr", "show", "scope", "global"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(cidr) = line.split_whitespace().nth(3) {
            let (ip, prefix) = cidr.split_once('/')?;
            let ip_u32 = ip.parse::<std::net::Ipv4Addr>().ok()?.into();
            let prefix: u8 = prefix.parse().ok()?;
            return Some(ipv4_broadcast(ip_u32, prefix));
        }
    }
    None
}

async fn cmd_discover(args: &[String]) -> Result<(), String> {
    let _lock = Lock::acquire()?;
    let mut cfg = Config::load();
    let (email, password) = credentials(&cfg)?;
    let timeout: u64 = opt_value(args, "--timeout", "8")
        .parse()
        .map_err(|_| "--timeout must be a number of seconds".to_string())?;
    let target = if args.iter().any(|a| a == "--target") {
        opt_value(args, "--target", "")
    } else if !cfg.discovery_target.is_empty() {
        cfg.discovery_target.clone()
    } else {
        local_broadcast().unwrap_or_else(|| "255.255.255.255".to_string())
    };
    let client = ApiClient::new(email, password);
    let mut discovery = client
        .discover_devices(target.clone(), timeout.clamp(1, 60))
        .await
        .map_err(|e| format!("discovery failed: {e}"))?;
    use tapo::StreamExt;
    let mut found = 0usize;
    while let Some(result) = discovery.next().await {
        let result = match result {
            Ok(r) => r,
            Err(_) => continue,
        };
        let class = match result.device_type() {
            DeviceType::Plug
            | DeviceType::PlugEnergyMonitoring
            | DeviceType::PowerStrip
            | DeviceType::PowerStripEnergyMonitoring
            | DeviceType::Light
            | DeviceType::ColorLight => classify(result.model()).is_some(),
            _ => false,
        };
        if !class {
            continue;
        }
        let (ip, _port) = result.address();
        let entry = DeviceEntry {
            id: result.device_id().to_string(),
            ip,
            model: result.model().to_string(),
            nickname: result.nickname().to_string(),
        };
        println!("found {} ({}) at {}", entry.nickname, entry.model, entry.ip);
        cfg.upsert_device(entry);
        found += 1;
    }
    cfg.save()?;
    refresh(&cfg, None).await?;
    if found == 0 {
        eprintln!("eld-tapo: no Tapo plug or bulb answered on {target}");
    }
    Ok(())
}

async fn cmd_add(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let ip = pos
        .first()
        .ok_or_else(|| "usage: eld-tapo add <ip-address>".to_string())?;
    let _lock = Lock::acquire()?;
    let mut cfg = Config::load();
    let (email, password) = credentials(&cfg)?;
    let client = ApiClient::new(email, password);
    let mut discovery = client
        .discover_devices(ip.clone(), 5)
        .await
        .map_err(|e| format!("cannot probe {ip}: {e}"))?;
    use tapo::StreamExt;
    let mut added = false;
    while let Some(result) = discovery.next().await {
        if let Ok(result) = result {
            if classify(result.model()).is_some() {
                let (addr, _) = result.address();
                cfg.upsert_device(DeviceEntry {
                    id: result.device_id().to_string(),
                    ip: addr,
                    model: result.model().to_string(),
                    nickname: result.nickname().to_string(),
                });
                added = true;
            }
        }
    }
    if !added {
        return Err(format!("no supported Tapo device answered at {ip}"));
    }
    cfg.save()?;
    refresh(&cfg, None).await?;
    Ok(())
}

async fn cmd_forget(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let target = pos
        .first()
        .ok_or_else(|| "usage: eld-tapo forget <device>".to_string())?;
    let mut cfg = Config::load();
    let st = state::read();
    let ids = resolve(&cfg, &st, target)?;
    for id in &ids {
        cfg.remove_device(id);
    }
    cfg.save()?;
    refresh(&cfg, None).await?;
    Ok(())
}

async fn cmd_poll(args: &[String]) -> Result<(), String> {
    let max_age: u64 = opt_value(args, "--max-age", "60")
        .parse()
        .unwrap_or(60);
    let cfg = Config::load();
    let st = state::read();
    let fresh = st
        .get("updatedAt")
        .and_then(|v| v.as_u64())
        .map(|t| state::now().saturating_sub(t) <= max_age)
        .unwrap_or(false);
    if fresh && st.get("devices").is_some() {
        return Ok(());
    }
    // Network I/O happens without the lock: the panel polls on a timer, and a
    // command arriving mid-poll must not lose the lock race for 20 s.
    let devices = collect_devices(&cfg, None).await?;
    let _lock = Lock::acquire()?;
    let error = state::read().get("error").cloned().unwrap_or(Value::Null);
    let composed = state::compose(&cfg, devices, error);
    state::write(&composed)?;
    Ok(())
}

async fn cmd_list(args: &[String]) -> Result<(), String> {
    let cfg = Config::load();
    if !cfg.configured() {
        eprintln!("eld-tapo: not set up yet: run `eld-tapo setup`");
        return Ok(());
    }
    let st = if state::read().get("devices").is_some() {
        state::read()
    } else {
        refresh(&cfg, None).await?
    };
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string_pretty(st.get("devices").unwrap_or(&Value::Null))
                .unwrap_or_default()
        );
        return Ok(());
    }
    let empty = json!([]);
    let devices = st.get("devices").unwrap_or(&empty);
    let devices = devices.as_array().cloned().unwrap_or_default();
    for d in &devices {
        let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let state_txt = match d.get("power").and_then(|v| v.as_bool()) {
            Some(true) => "on",
            Some(false) => "off",
            None => "-",
        };
        let bright = d
            .get("brightness")
            .and_then(|v| v.as_u64())
            .map(|b| format!(" {b}%"))
            .unwrap_or_default();
        println!("{name}\t{state_txt}{bright}");
    }
    for g in st.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let name = g.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let on = g.get("onCount").and_then(|v| v.as_u64()).unwrap_or(0);
        println!("{name} (group)\t{on} on");
    }
    Ok(())
}

async fn cmd_power(args: &[String], mode: &str) -> Result<(), String> {
    let pos = positional(args);
    if pos.is_empty() {
        return Err(format!("usage: eld-tapo {mode} <device|group|all>"));
    }
    let _lock = Lock::acquire()?;
    let cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    let (email, password) = credentials(&cfg)?;
    for id in &targets {
        let Some(entry) = cfg.device(id) else { continue };
        let control = connect(&email, &password, entry).await?;
        let on = match mode {
            "on" => true,
            "off" => false,
            _ => {
                let info = control.info_json().await?;
                !info.get("device_on").and_then(|v| v.as_bool()).unwrap_or(false)
            }
        };
        control.set_power(on).await?;
    }
    reapply(&cfg, &targets).await?;
    Ok(())
}

async fn cmd_brightness(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    if pos.len() < 2 {
        return Err("usage: eld-tapo brightness <device|group|all> <0-100|+n|-n>".to_string());
    }
    let _lock = Lock::acquire()?;
    let cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    let spec = &pos[1];
    let (email, password) = credentials(&cfg)?;
    for id in &targets {
        let Some(entry) = cfg.device(id) else { continue };
        let control = connect(&email, &password, entry).await?;
        let current = control
            .info_json()
            .await
            .ok()
            .and_then(|i| i.get("brightness").and_then(|v| v.as_u64()))
            .unwrap_or(50) as i64;
        let value = if let Some(rest) = spec.strip_prefix('+') {
            current + rest.parse::<i64>().map_err(|_| format!("bad value {spec:?}"))?
        } else if let Some(rest) = spec.strip_prefix('-') {
            current - rest.parse::<i64>().map_err(|_| format!("bad value {spec:?}"))?
        } else {
            spec.parse::<i64>().map_err(|_| format!("bad value {spec:?}"))?
        };
        let value = value.clamp(1, 100) as u8;
        control.set_brightness(value).await?;
    }
    reapply(&cfg, &targets).await?;
    Ok(())
}

async fn cmd_color(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    if pos.len() < 1 {
        return Err("usage: eld-tapo color <device> [#rrggbb|red|...|warm|white]".to_string());
    }
    if pos.len() == 1 {
        let cfg = Config::load();
        let st = state::read();
        let ids = resolve(&cfg, &st, &pos[0])?;
        for id in &ids {
            let d = st
                .get("devices")
                .and_then(|v| v.as_array())
                .and_then(|a| a.iter().find(|d| d.get("id").and_then(|v| v.as_str()) == Some(id)));
            let name = d
                .and_then(|d| d.get("name").and_then(|v| v.as_str()))
                .unwrap_or(id);
            let color = d.and_then(|d| d.get("color")).and_then(|v| v.as_str());
            let temp = d.and_then(|d| d.get("colorTemp")).and_then(|v| v.as_u64());
            match (color, temp) {
                (Some(c), _) => println!("{name}: {c}"),
                (None, Some(k)) => println!("{name}: {k} K (white)"),
                _ => println!("{name}: no colour reported"),
            }
        }
        return Ok(());
    }
    let _lock = Lock::acquire()?;
    let cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    let spec = parse_color(&pos[1])?;
    let (email, password) = credentials(&cfg)?;
    for id in &targets {
        let Some(entry) = cfg.device(id) else { continue };
        let control = connect(&email, &password, entry).await?;
        match spec {
            ColorSpec::Hsv(h, s) => control.set_hsv(h, s).await?,
            ColorSpec::Temp(k) => control.set_temp(k).await?,
        }
    }
    reapply(&cfg, &targets).await?;
    Ok(())
}

async fn cmd_temp(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    if pos.len() < 2 {
        return Err("usage: eld-tapo temp <device|group|all> <kelvin>".to_string());
    }
    let _lock = Lock::acquire()?;
    let cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    let kelvin: u16 = pos[1]
        .parse()
        .map_err(|_| format!("bad kelvin value {:?}", pos[1]))?;
    let (email, password) = credentials(&cfg)?;
    for id in &targets {
        let Some(entry) = cfg.device(id) else { continue };
        let control = connect(&email, &password, entry).await?;
        control.set_temp(kelvin.clamp(2500, 9000)).await?;
    }
    reapply(&cfg, &targets).await?;
    Ok(())
}

async fn cmd_rename(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    if pos.len() < 2 {
        return Err("usage: eld-tapo rename <device> <new name>".to_string());
    }
    let mut cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    let id = &targets[0];
    let name = pos[1..].join(" ");
    if name.is_empty() {
        cfg.aliases.remove(id);
    } else {
        cfg.aliases.insert(id.clone(), name);
    }
    cfg.save()?;
    let mut st = state::read();
    if let Some(arr) = st.as_object_mut().and_then(|o| o.get_mut("devices")).and_then(|v| v.as_array_mut()) {
        for d in arr.iter_mut() {
            if d.get("id").and_then(|v| v.as_str()) == Some(id) {
                let entry = DeviceEntry {
                    id: id.clone(),
                    ip: d.get("ip").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    model: d.get("sku").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    nickname: String::new(),
                };
                let view = state::device_view(&cfg, &entry, None, false);
                let online = d.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
                let mut view = view;
                view["online"] = json!(online);
                if !online {
                    view["power"] = d.get("power").cloned().unwrap_or(Value::Null);
                }
                *d = view;
            }
        }
    }
    state::write(&st)?;
    Ok(())
}

async fn cmd_hide(args: &[String], hide: bool) -> Result<(), String> {
    let pos = positional(args);
    if pos.is_empty() {
        return Err("usage: eld-tapo hide|unhide <device>".to_string());
    }
    let mut cfg = Config::load();
    let st = state::read();
    let targets = resolve(&cfg, &st, &pos[0])?;
    for id in &targets {
        cfg.hidden.retain(|h| h != id);
        if hide {
            cfg.hidden.push(id.clone());
        }
    }
    cfg.save()?;
    refresh(&cfg, None).await?;
    Ok(())
}

async fn cmd_group(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let action = pos.first().map(|s| s.as_str()).unwrap_or("");
    match action {
        "list" => {
            let cfg = Config::load();
            for (name, members) in &cfg.groups {
                println!("{name}: {}", members.join(", "));
            }
            Ok(())
        }
        "set" => {
            if pos.len() < 2 {
                return Err("usage: eld-tapo group set <name> <device...>".to_string());
            }
            let mut cfg = Config::load();
            let st = state::read();
            let mut members = Vec::new();
            for target in &pos[2..] {
                members.extend(resolve(&cfg, &st, target)?);
            }
            cfg.groups.insert(pos[1].clone(), members);
            cfg.save()?;
            let devices = st.get("devices").cloned().unwrap_or_else(|| json!([]));
            let devices = devices.as_array().cloned().unwrap_or_default();
            let error = st.get("error").cloned().unwrap_or(Value::Null);
            let composed = state::compose(&cfg, devices, error);
            state::write(&composed)?;
            Ok(())
        }
        "remove" => {
            if pos.len() < 2 {
                return Err("usage: eld-tapo group remove <name>".to_string());
            }
            let mut cfg = Config::load();
            if cfg.groups.remove(&pos[1]).is_none() {
                return Err(format!("no group called {:?}", pos[1]));
            }
            cfg.save()?;
            let st = state::read();
            let devices = st.get("devices").cloned().unwrap_or_else(|| json!([]));
            let devices = devices.as_array().cloned().unwrap_or_default();
            let error = st.get("error").cloned().unwrap_or(Value::Null);
            let composed = state::compose(&cfg, devices, error);
            state::write(&composed)?;
            Ok(())
        }
        _ => Err("usage: eld-tapo group <set|list|remove> ...".to_string()),
    }
}

async fn cmd_theme(args: &[String]) -> Result<(), String> {
    let pos = strip_dashdash(args);
    let action = pos.first().map(|s| s.as_str()).unwrap_or("status");
    let mut cfg = Config::load();
    match action {
        "status" => {
            println!(
                "{}",
                json!({"followsTheme": cfg.follow_theme, "note": "theme colours are not applied automatically yet"})
            );
            Ok(())
        }
        "follow" | "unfollow" => {
            let target = pos
                .get(1)
                .ok_or_else(|| format!("usage: eld-tapo theme {action} <device|group|all>"))?;
            let key = if target == "all" {
                "all".to_string()
            } else {
                let st = state::read();
                let ids = resolve(&cfg, &st, target)?;
                if ids.len() == 1 {
                    ids[0].clone()
                } else {
                    format!("group:{target}")
                }
            };
            cfg.follow_theme.retain(|f| f != &key);
            if action == "follow" {
                cfg.follow_theme.push(key);
            }
            cfg.save()?;
            let st = state::read();
            let devices = st.get("devices").cloned().unwrap_or_else(|| json!([]));
            let devices = devices.as_array().cloned().unwrap_or_default();
            let error = st.get("error").cloned().unwrap_or(Value::Null);
            let composed = state::compose(&cfg, devices, error);
            state::write(&composed)?;
            Ok(())
        }
        _ => Err("usage: eld-tapo theme <status|follow|unfollow> ...".to_string()),
    }
}

async fn cmd_doctor(_args: &[String]) -> Result<(), String> {
    let cfg = Config::load();
    println!("config: {}", crate::paths::config_path().display());
    println!("secret-tool: {}", if keyring::tool_present() { "installed" } else { "missing" });
    match credentials(&cfg) {
        Ok((email, _)) => println!("account: {email} ({})", cfg.key_store),
        Err(e) => {
            println!("account: {e}");
            return Err(e);
        }
    }
    if cfg.devices.is_empty() {
        println!("devices: none configured; run `eld-tapo discover`");
        return Ok(());
    }
    let _lock = Lock::acquire()?;
    let (email, password) = credentials(&cfg)?;
    for entry in &cfg.devices {
        match connect(&email, &password, entry).await {
            Ok(c) => match c.info_json().await {
                Ok(info) => println!(
                    "{}: {} ({}) online, on={}",
                    entry.ip,
                    info.get("nickname").and_then(|v| v.as_str()).unwrap_or("?"),
                    entry.model,
                    info.get("device_on").and_then(|v| v.as_bool()).unwrap_or(false)
                ),
                Err(e) => println!("{}: {} answers but read failed: {e}", entry.ip, entry.model),
            },
            Err(e) => println!("{}: {} unreachable: {e}", entry.ip, entry.model),
        }
    }
    Ok(())
}

pub async fn dispatch(args: Vec<String>, notify: bool) -> i32 {
    if args.is_empty() {
        eprintln!("usage: eld-tapo <setup|discover|add|forget|poll|list|on|off|toggle|brightness|color|temp|rename|hide|unhide|group|scenes|theme|dismiss|doctor> ...");
        return 2;
    }
    let result: Result<(), String> = match args[0].as_str() {
        "setup" => cmd_setup(&args[1..]).await,
        "setup-save" => cmd_setup_save(&args[1..]).await,
        "forget-key" => cmd_forget_key(&args[1..]).await,
        "discover" => cmd_discover(&args[1..]).await,
        "add" => cmd_add(&args[1..]).await,
        "forget" | "remove" => cmd_forget(&args[1..]).await,
        "poll" => cmd_poll(&args[1..]).await,
        "list" => cmd_list(&args[1..]).await,
        "on" | "off" | "toggle" => cmd_power(&args[1..], &args[0]).await,
        "brightness" => cmd_brightness(&args[1..]).await,
        "color" => cmd_color(&args[1..]).await,
        "temp" => cmd_temp(&args[1..]).await,
        "rename" => cmd_rename(&args[1..]).await,
        "hide" => cmd_hide(&args[1..], true).await,
        "unhide" => cmd_hide(&args[1..], false).await,
        "group" => cmd_group(&args[1..]).await,
        "scenes" => {
            println!("[]");
            Ok(())
        }
        "theme" => cmd_theme(&args[1..]).await,
        "demo" => Err("demo mode is not available in the Tapo plugin yet".to_string()),
        "dismiss" => {
            let mut st = state::read();
            st["error"] = Value::Null;
            state::write(&st).map_err(|e| e)
        }
        "doctor" => cmd_doctor(&args[1..]).await,
        other => {
            eprintln!("eld-tapo: unknown command {other:?}");
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        Err(msg) => {
            let _ = state::record_error(&msg);
            eprintln!("eld-tapo: {msg}");
            if notify {
                notify_send("Tapo command failed");
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broadcast_math() {
        let ip: u32 = "192.168.1.42".parse::<std::net::Ipv4Addr>().unwrap().into();
        assert_eq!(ipv4_broadcast(ip, 24), "192.168.1.255");
        assert_eq!(ipv4_broadcast(ip, 16), "192.168.255.255");
        assert_eq!(ipv4_broadcast(ip, 25), "192.168.1.127");
    }
}
