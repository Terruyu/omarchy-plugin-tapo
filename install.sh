#!/bin/bash
# Install the Tapo plugin into the Omarchy shell.
#
#   ./install.sh          copy the plugin into ~/.config/omarchy/plugins
#   ./install.sh --link   symlink this checkout instead (for development)
#
# The helper is a prebuilt Rust binary at bin/eld-tapo (x86_64 Linux). If it is
# missing, it is rebuilt from the sources in helper/ (the `tapo` crate, pinned
# to a git tag) — that fallback needs cargo.

set -euo pipefail

mode=${1:-}
if [[ -n $mode && $mode != "--link" ]] || (( $# > 1 )); then
  echo "usage: ./install.sh [--link]" >&2
  exit 2
fi

source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
plugin_id="com.terruyu.tapo"
plugins_root="$HOME/.config/omarchy/plugins"
plugin_dir="$plugins_root/$plugin_id"
bin_link="$HOME/.local/bin/eld-tapo"

omarchy plugin validate "$source_dir"

if [[ ! -x $source_dir/bin/eld-tapo ]]; then
  if ! command -v cargo >/dev/null; then
    echo "bin/eld-tapo is missing and cargo is not installed; cannot rebuild the helper." >&2
    echo "Install Rust (rustup.rs) and rerun, or restore bin/eld-tapo from the repository." >&2
    exit 1
  fi
  echo "bin/eld-tapo missing: rebuilding the helper from source..."
  cargo build --release --locked --manifest-path "$source_dir/helper/Cargo.toml"
  mkdir -p "$source_dir/bin"
  install -m 755 "$source_dir/helper/target/release/eld-tapo" "$source_dir/bin/eld-tapo"
fi

mkdir -p "$plugins_root"

if [[ $mode == "--link" ]]; then
  if [[ -e $plugin_dir && ! -L $plugin_dir ]]; then
    echo "$plugin_dir exists and is not a symlink; remove it first." >&2
    exit 1
  fi
  ln -sfn "$source_dir" "$plugin_dir"
  echo "Linked. The shell does not watch through symlinks: run 'omarchy restart shell' after QML edits."
else
  if [[ -L $plugin_dir ]]; then rm "$plugin_dir"; fi
  mkdir -p "$plugin_dir/bin"
  # 'omarchy plugin add' clones the repo straight into the plugins dir: then
  # source and destination are the same directory and there is nothing to copy.
  same_dir=0
  if [[ -d $plugin_dir ]] && [[ $(cd -- "$source_dir" && pwd -P) == $(cd -- "$plugin_dir" && pwd -P) ]]; then
    same_dir=1
  fi
  if (( same_dir )); then
    echo "The plugin directory is this checkout; nothing to copy."
  else
    for file in manifest.json BarWidget.qml Panel.qml LICENSE README.md CHANGELOG.md; do
      install -m 644 "$source_dir/$file" "$plugin_dir/$file"
    done
    install -m 755 "$source_dir/bin/eld-tapo" "$plugin_dir/bin/eld-tapo"
  fi
fi

# Put eld-tapo on the PATH, but never replace someone else's file there.
mkdir -p "$HOME/.local/bin"
if [[ -e $bin_link || -L $bin_link ]] && [[ $(readlink "$bin_link" 2>/dev/null) != "$plugin_dir/bin/eld-tapo" ]]; then
  echo "Note: $bin_link already exists and is not ours; left it alone." >&2
else
  ln -sfn "$plugin_dir/bin/eld-tapo" "$bin_link"
fi

omarchy-shell shell rescanPlugins
omarchy plugin enable "$plugin_id" --section right

config_home=${XDG_CONFIG_HOME:-}
[[ $config_home == /* ]] || config_home="$HOME/.config"
if [[ -r "$config_home/eld-tapo/config.json" ]]; then
  printf '\n%s\n' "Tapo is in the bar."
else
  printf '\n%s\n' "Tapo is in the bar. Click it to connect your devices,"
  printf '%s\n' "or run: eld-tapo setup"
fi
