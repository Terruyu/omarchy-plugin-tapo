# Tapo Devices for Omarchy

Your TP-Link Tapo plugs and bulbs in the Omarchy bar: switch them on and off, set brightness, colour and white temperature, and control rooms of devices as groups. Everything happens on your local network — the helper speaks KLAP or TPAP, whichever protocol your device's firmware uses, so no cloud traffic is needed for control. Setup happens in the panel, and your Tapo password goes to your keyring (a plaintext fallback exists only behind an explicit `--allow-file` opt-in), never into the shell's settings or onto a command line.

In the bar it is a single bulb. It lights up, in your theme's accent colour, while any device is on.

Version 0.1.0 · MIT licensed

> **Unofficial.** This is an independent community plugin, forked from [omarchy-plugin-govee](https://github.com/eldtechnologies/omarchy-plugin-govee). It is not made, endorsed, or supported by TP-Link or by the Omarchy project.

## Supported devices

Tested with the underlying [`tapo`](https://github.com/mihai-dinculescu/tapo) crate (pinned to git tag `v0.13.0`):

| Family | Models | What the plugin can do |
| --- | --- | --- |
| Plugs | P100, P105, P110, P110M, P115, P125, P125M, TP10 | on/off |
| White bulbs | L510, L520, L610 | on/off, brightness |
| Colour bulbs | L430C, L430P, L530, L531, L535, L630 | on/off, brightness, colour (hex), white temperature |

Only P110 and L530 are validated on real hardware so far — see *Validation status*.
Whether a device speaks KLAP or TPAP does not matter: since firmware 1.4.x the protocol depends on the *Third-Party Compatibility* switch in the Tapo app, and the helper uses whichever the device announces. Cameras, hubs, sensors, switches and light strips are discovered but not controlled yet. Tapo devices have no scenes, so the scenes section is empty.

## Requirements

* Omarchy with the Quickshell-based Omarchy shell
* Tapo plugs or bulbs on the same network (same subnet as the computer)
* none at install: the helper binary ships in the repo. `cargo` is only needed to rebuild it from `helper/` if `bin/eld-tapo` is missing
* `secret-tool` from `libsecret` and a keyring such as `gnome-keyring` (both ship with Omarchy) to keep the password in the keyring; optional
* Also used when present: `ip` (to find the local subnet broadcast), `notify-send` for `--notify`
* A Tapo account (the email and password you use in the Tapo app). Local control needs them too: every command is signed with them.

## Install

omarchy plugin add https://github.com/Terruyu/omarchy-plugin-tapo --enable

This clones the repository into `~/.config/omarchy/plugins/com.terruyu.tapo` and enables it. The helper binary `bin/eld-tapo` (prebuilt, x86_64 Linux) ships in the repo, so no build step is needed; `omarchy plugin add` never runs install scripts, and `install.sh` (which also puts `eld-tapo` on your `PATH`) only rebuilds from `helper/` with cargo if the binary is missing. Then click the bulb in the bar.

Developing on the installed copy: `~/.config/omarchy/plugins/com.terruyu.tapo/install.sh --link` (see *Developing*).

## Setup

Tapo has no third-party cloud API, so the plugin uses your **Tapo account credentials**, even for local control.

* **In the panel**: click the bulb → fill **Tapo account email** and **Tapo password** → Connect. The password is stored in your keyring (service `eld-tapo`) via `secret-tool`. If the keyring write fails or is canceled, nothing is written to disk and the panel shows the error.
* **In a terminal**: `eld-tapo setup` (prompts for email, then password with echo disabled), then `eld-tapo discover`. Same keyring-first rule; `eld-tapo setup --allow-file` opts into storing the password in `~/.config/eld-tapo/config.json` instead — written owner-only (0600, atomic replace) only when the keyring is unavailable.

> Account created with **Google sign-in**? The helper needs a TP-Link ID password. In the Tapo app: *Me → Account and security → set/change password*, then use that email + password here. Some accounts with 2FA ask for a verification code in the app on first third-party login — approve it, then retry.

## Finding your devices

```bash
eld-tapo discover                                  # scan the local subnet broadcast, add every plug/bulb found
eld-tapo discover --target 192.168.1.255 --timeout 15   # force a subnet / wait longer
eld-tapo add 192.168.1.50                          # probe one address directly
```

To get a device's IP: Tapo app → the device → gear → device info.

Discovered devices are remembered by address in `~/.config/eld-tapo/config.json`. If the router gives a device a new address, run `discover` again. `eld-tapo doctor` checks the account and every remembered device.

## Using it

### Bar widget

* **Click** the bulb → opens the panel. **Middle-click** → toggle all (or all off, see settings). **Right-click** → refresh. **Scroll** → dim/brighten the bulbs that are on.
* The bulb is lit while any device is on; the tooltip lists what is on.

### Panel

* Header shows **TAPO · x/y ON** (hidden while the account form is open), All on / All off, and a refresh.
* Sections, in order: **GROUPS**, **LIGHTS**, **PLUGS**. Each row: switch, brightness slider while on (bulbs only), a dot in its current colour, its name.
* **Click a device's name** (or press **E**) to expand: colour swatches, hue strip, a **`#rrggbb` hex field + Apply** button, warm-to-cool white slider (colour bulbs), the name field (Enter or Save to rename, empty = back to the Tapo nickname), and Hide.
* **New group** at the bottom: name + member devices. Click a group's name → Edit group.
* Footer links: Add/Change account, Refresh; shows the plugin version.
* Keyboard: ↑/↓ select, Enter switch, ←/→ dim/brighten by 10%, E colours, A all, R refresh, Esc close.

### CLI reference

Every panel action is a command. A target is a device name (a unique part of it is enough), a group name, a device id, or `all`. Commands pass targets on stdin when run from the panel (`--args-stdin`), never on the command line.

| Command | What it does |
| --- | --- |
| `eld-tapo setup [--allow-file]` | Interactive setup: prompts for email, then password (echo off); stores the password in the keyring — on failure, errors out unless `--allow-file` is given (then config file, 0600); refreshes state. |
| `eld-tapo setup-save [--allow-file]` | Same, non-interactive: reads `email\npassword` (or a JSON `{"email","password"}` line) from stdin. Used by the panel. Prints `{"devices":N,"keyStore":"keyring"}`; fails without writing anything if the keyring refuses, unless `--allow-file`. |
| `eld-tapo forget-key` | Removes the stored credentials (keyring + config). |
| `eld-tapo discover [--target IP] [--timeout S]` | UDP broadcast discovery on the local subnet (default: computed from `ip addr`, fallback `255.255.255.255`); adds every supported plug/bulb found, then refreshes. |
| `eld-tapo add <ip>` | Probes one address and adds the device if supported. |
| `eld-tapo forget <device>` | Removes a device (and its name/hidden/group memberships), refreshes. |
| `eld-tapo poll [--max-age S]` | Refreshes `state.json` from every configured device; skips the network if the state is younger than `--max-age` (default 60). Run by the panel on a timer. |
| `eld-tapo list [--json]` | Prints every device and its state (name, on/off, brightness). `--json` prints the raw device list, including the current `color` (hex) and `colorTemp` (kelvin). |
| `eld-tapo on \| off \| toggle <target>` | Power. `toggle` flips the current state per device. |
| `eld-tapo brightness <target> <0-100>\|+n\|-n` | Brightness (bulbs only). Relative steps are resolved against the device's current value. |
| `eld-tapo color <target> <#rrggbb\|red\|orange\|yellow\|green\|cyan\|blue\|purple\|pink\|warm\|white>` | Sets colour (colour bulbs). `warm`/`white` mean 2700 K / 6500 K white. |
| `eld-tapo color <target>` | **No value: prints the current colour** (hex, or `NNNN K (white)`). |
| `eld-tapo temp <target> <kelvin>` | White temperature, clamped to 2500–9000 K. |
| `eld-tapo rename <target> <new name...>` | Local name override, stored in config; empty name reverts to the Tapo nickname. |
| `eld-tapo hide \| unhide <target>` | Hides from the panel and from `all` (shown dimmed if `showHidden` is on). |
| `eld-tapo group set <name> <device...>` / `group list` / `group remove <name>` | Manage groups. |
| `eld-tapo scenes --json -- <target>` | Always `[]` — Tapo devices have no scenes. |
| `eld-tapo theme status\|follow\|unfollow <target>` | Records theme-follow flags (colours are not applied automatically yet). |
| `eld-tapo dismiss` | Clears the last error shown in the panel. |
| `eld-tapo doctor` | Checks secret-tool, credentials, and each configured device (online, on/off). |
| `eld-tapo demo on\|off` | Not available in the Tapo fork. |

Global flags: `--notify` (desktop notification on failure, for keybindings), `--args-stdin` (read the command as one JSON list of strings on stdin — used by the panel so names never appear in a process list).

Examples, grouped by task:

```bash
# See what is there
eld-tapo list                          # table: name, on/off, brightness
eld-tapo list --json                   # raw state, incl. current colour (hex)
eld-tapo doctor                        # account + every device reachable?

# Power
eld-tapo on "Prise salon"              # one device (name, id, group or all)
eld-tapo off all
eld-tapo toggle                        # all: off if any is on, else on

# Light (bulbs)
eld-tapo brightness "Ampoule" 40      # 0-100, or relative: +10 / -10
eld-tapo color "Ampoule" "#ff8800"    # hex, or a name: red green blue warm white ...
eld-tapo color "Ampoule"               # print the current colour
eld-tapo temp all 2700                 # white temperature in kelvin

# Organise
eld-tapo rename "VFY=" "Prise salon"   # local name (empty = back to Tapo nickname)
eld-tapo hide "Prise salon"            # out of the panel and out of 'all'
eld-tapo group set Bureau "Ampoule" "Prise salon"
eld-tapo group list
```

### Keybindings and IPC

Add to `~/.config/hypr/bindings.lua` (check the keys are free with `omarchy menu keybindings --print`). `--notify` shows a desktop notification when the command fails:

```lua
o.bind("SUPER + ALT + L", "Toggle Tapo devices", "eld-tapo --notify toggle")
o.bind("SUPER + CTRL + ALT + BRACKETRIGHT", "Brighter bulbs", "eld-tapo --notify brightness all +10")
o.bind("SUPER + CTRL + ALT + BRACKETLEFT", "Dimmer bulbs", "eld-tapo --notify brightness all -10")
```

The panel also answers IPC, e.g. from another script:

```bash
omarchy-shell com.terruyu.tapo toggle     # also: open, close, refresh
```

## Configuration

Settings → Bar → Tapo Devices, or in `~/.config/omarchy/shell.json`:

| Setting | Default | What it does |
| --- | --- | --- |
| `refresh` | `balanced` | Background poll interval while the panel is closed: `fast` 30 s, `balanced` 60 s, `efficient` 5 min |
| `middleClick` | `toggle-all` | `toggle-all`, `off-all`, or `nothing` |
| `scrollStep` | `10` | Brightness step per scroll notch on the bar icon; `0` disables |
| `showHidden` | `false` | Show hidden devices in the panel, dimmed |

## Files

The helper keeps its own files out of the shell's:

* `~/.config/eld-tapo/config.json` (mode 0600): `email`, `keyStore` (`keyring`/`file`), `password` (only with an explicit `--allow-file` opt-in), `devices` (`id`, `ip`, `model`, `nickname`), `aliases`, `hidden`, `groups`, `followTheme`, `discoveryTarget`.
* `~/.local/state/eld-tapo/state.json`: what the panel shows — `configured`, `keyStore`, `devices[]` (`id`, `sku`, `name`, `kind`, `ip`, `online`, `power`, `brightness`, `color`, `colorTemp`, `mode`, `supports`, `hidden`, …), `groups[]`, `error`, `updatedAt`. The panel reads at most 1 MiB of it.
* Keyring entry: `secret-tool lookup service eld-tapo account tapo`.

## How it works

The shell runs QML only. Everything that talks to the network or touches the key is `bin/eld-tapo`, a Rust binary built from `helper/` on the [`tapo`](https://github.com/mihai-dinculescu/tapo) crate (git tag `v0.13.0`):

* **Protocol**: KLAP or TPAP login directly to the device's IP, whichever the device announces — no cloud hop. Discovery uses Tapo's UDP broadcast discovery.
* **State**: the helper writes `state.json`, then the panel reacts. The lock file only guards state writes (a stale lock is reclaimed after 30 s), so a panel command never waits on a running poll. Panel commands arrive as one JSON line on stdin.

## Validation status

**Validated on real hardware — P110 plugs and L530 bulbs:**

* Terminal: account setup, `discover` / `add`, `list`, `on` / `off` / `toggle`, brightness, colour, white temperature, `doctor`
* Panel: on/off switch, colour change via the picker swatches **and** the `#rrggbb` hex field

**Theoretical / not yet exercised on hardware:**

* Other models: P100, P105, P115, P125, TP10, L430, L510, L520, L531, L535, L610, L630
* Panel brightness slider and white-temperature slider
* Groups, rename/hide from the panel
* Keyring storage on a real desktop session (tests exercised the `--allow-file` path only)

## Troubleshooting

* `eld-tapo doctor` — first thing to run: account, keyring, and per-device reachability.
* `discover` finds nothing: check the device is on the same subnet (`ip -4 -o addr show scope global`), try `--target <subnet>.255 --timeout 15`, or `add <ip>` directly.
* `Unauthorized` / `FORBIDDEN`: wrong TP-Link ID password, account locked after too many attempts, or a 2FA code pending in the Tapo app.
* KLAP vs TPAP: no action needed — the helper auto-detects. If a device was bought recently and refuses everything, toggle *Third-Party Compatibility* in the Tapo app once and retry.
* Panel empty but CLI works: update (`git pull`), rebuild the helper, then `omarchy restart shell`.

## Removing it

From the plugin directory:

```bash
./uninstall.sh            # removes the plugin; asks before deleting stored data
./uninstall.sh --purge    # also deletes credentials, groups and state, without asking
```

Or with Omarchy only: `omarchy plugin remove com.terruyu.tapo` removes the plugin folder; then clean up by hand:

```bash
rm -rf ~/.config/eld-tapo ~/.local/state/eld-tapo
secret-tool clear service eld-tapo
```

Deleting the password locally does not change your Tapo account password.

## Developing

```bash
./install.sh --link                                       # symlink the checkout into the plugins dir
omarchy restart shell                                     # after QML edits: no watching through the symlink
cargo test --locked --manifest-path helper/Cargo.toml    # helper unit tests (no device needed)
cargo build --release --locked --manifest-path helper/Cargo.toml   # rebuild the helper from source
install -m 755 helper/target/release/eld-tapo bin/eld-tapo            # replace the shipped binary
git add bin/eld-tapo && git commit -m 'Rebuild bin/eld-tapo'            # keep the shipped binary in sync
```

CI runs the same build + tests + manifest validation + shellcheck on every push to `main`.

## Disclaimer

Tapo and TP-Link are trademarks of TP-Link Systems Inc. This plugin uses an unofficial, reverse-engineered local protocol and is not affiliated with or endorsed by TP-Link.

## License

MIT. See LICENSE. Forked from [omarchy-plugin-govee](https://github.com/eldtechnologies/omarchy-plugin-govee) by ELD Technologies (MIT).
