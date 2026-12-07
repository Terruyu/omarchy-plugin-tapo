#!/bin/bash
# Remove the Tapo plugin. --purge also deletes the stored password, groups and state;
# --keep-config keeps them without asking.

set -euo pipefail

purge=${1:-}
if [[ -n $purge && $purge != "--purge" && $purge != "--keep-config" ]] || (( $# > 1 )); then
  echo "usage: ./uninstall.sh [--purge | --keep-config]" >&2
  exit 2
fi

# XDG base directories must be absolute; anything else means the default.
xdg() { if [[ ${1:-} == /* ]]; then printf '%s' "$1"; else printf '%s' "$2"; fi; }

plugin_id="com.terruyu.tapo"
plugin_dir="$HOME/.config/omarchy/plugins/$plugin_id"
config_dir="$(xdg "${XDG_CONFIG_HOME:-}" "$HOME/.config")/eld-tapo"
state_dir="$(xdg "${XDG_STATE_HOME:-}" "$HOME/.local/state")/eld-tapo"
bin_link="$HOME/.local/bin/eld-tapo"
hooks_dir="$HOME/.config/omarchy/hooks/theme-set.d"

omarchy plugin disable "$plugin_id" 2>/dev/null || true
if [[ -L $plugin_dir ]]; then rm "$plugin_dir"; else rm -rf "$plugin_dir"; fi
# Only our own link, and only our own theme hook.
if [[ -L $bin_link && $(readlink "$bin_link") == "$plugin_dir/bin/eld-tapo" ]]; then rm "$bin_link"; fi
if [[ -f $hooks_dir/eld-tapo ]] && grep -q "Installed by eld-tapo" "$hooks_dir/eld-tapo"; then
  rm "$hooks_dir/eld-tapo"
fi
rm -f "$hooks_dir"/.eld-tapo.*.tmp "$hooks_dir"/eld-tapo.tmp.*
omarchy-shell shell rescanPlugins 2>/dev/null || true

if [[ -z $purge && -t 0 ]]; then
  read -rp "Delete the stored password, groups and state too? [y/N] " answer || answer=""
  if [[ $answer == [yY]* ]]; then purge="--purge"; fi
fi
if [[ $purge == "--purge" ]]; then
  rm -rf "$config_dir" "$state_dir"
  if command -v secret-tool >/dev/null && ! error=$(secret-tool clear service eld-tapo 2>&1); then
    # No Secret Service at all means there is no key there to delete.
    if ! grep -qE "org\.freedesktop\.secrets was not provided by any|ServiceUnknown|Cannot autolaunch D-Bus|Cannot spawn a message bus|DBUS_SESSION_BUS_ADDRESS" <<<"$error"; then
      echo "Removed, but the keyring did not delete the password ($error). Remove it with:" >&2
      echo "  secret-tool clear service eld-tapo" >&2
      exit 1
    fi
  fi
  echo "Removed. Deleting the local copy does not change your Tapo account password."
else
  echo "Removed. Your config is still in $config_dir and the state in $state_dir"
fi
