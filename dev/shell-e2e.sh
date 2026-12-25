#!/usr/bin/env bash
# Runs the shell on tezzeret in a headless river and uses it: types into the
# launcher, clicks the bar, the tray and a notification, and unplugs the mouse.
# Drawn in software, so give it a minute. Needs what `nix develop .#shell` has,
# TEZZERET_BIN, POKE_BIN and PANEL_BIN (see dev/e2e.sh), and a session bus:
#
# dbus-run-session dev/shell-e2e.sh [DIR]   screenshots and logs go to DIR
set -euo pipefail

out=$(realpath -m "${1:-$(mktemp -d)}")
mkdir -p "$out"
run=$(mktemp -d)
chmod 700 "$run"
pids=()
finish() {
  kill "${pids[@]}" 2>/dev/null || true
  rm -rf "$run"
}
trap finish EXIT

unset WAYLAND_DISPLAY DISPLAY
export XDG_RUNTIME_DIR=$run HOME=$run/home USER=${USER:-tester}
export XDG_CONFIG_HOME=$HOME/.config XDG_CACHE_HOME=$HOME/.cache XDG_DATA_HOME=$HOME/.local/share
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 POKE_EXTENT=1280x720
export NO_COLOR=1

mkdir -p "$XDG_DATA_HOME/applications"
cat >"$XDG_DATA_HOME/applications/trial.desktop" <<C
[Desktop Entry]
Type=Application
Name=Trial
Exec=touch $run/launched
C

river -no-xwayland -c "exec $TEZZERET_BIN 2>$out/tezzeret.log" 2>"$out/river.log" &
pids+=($!)
for _ in $(seq 100); do
  [ -S "$run/wayland-1" ] && break
  sleep 0.1
done
export WAYLAND_DISPLAY=wayland-1

# Keeps a mouse and keyboard plugged in between the others' clicks and keys.
"$POKE_BIN" move 640 360 run "sleep 1000" &
devices=$!
pids+=("$devices")

"$SHELL_BIN" >"$out/shell.log" 2>&1 &
shell=$!
pids+=("$shell")

poke() { timeout 30 "$POKE_BIN" "$@"; }
msg() { timeout 60 "$SHELL_BIN" msg "$@"; }
passed=0
# check NAME COMMAND...: until it succeeds, for 15 seconds.
check() {
  local name=$1
  shift
  for _ in $(seq 75); do
    if "$@"; then
      passed=$((passed + 1))
      echo "ok    $name"
      return
    fi
    sleep 0.2
  done
  grim "$out/failed.png" || true
  echo "FAIL  $name"
  tail -20 "$out/shell.log"
  exit 1
}
# Panels take a few slow frames to open.
settle() { sleep "${1:-3}"; }
says() { grep -qF -- "$2" "$1" 2>/dev/null; }
workspaces() { [ "$("$PANEL_BIN")" = "$1" ]; }

listening() { "$SHELL_BIN" msg media next 2>/dev/null; }
# It answers before it has drawn anything, and the first frame builds shaders.
drawn() { [ "$(grim -t ppm -g "0,0 34x720" - | tr -d '\000' | wc -c)" -gt 1000 ]; }
for _ in $(seq 240); do
  drawn && break
  sleep 0.5
done
check "the bar shows up" drawn
check "the shell answers" listening
if msg toggle nonsense 2>/dev/null; then
  echo "FAIL  a wrong word is an error"
  exit 1
fi

# The launcher finds an app by typing and starts it. The first look for apps
# takes a while.
settle 5
msg toggle launcher
settle
grim "$out/launcher.png"
poke tap t tap r run "sleep 1" tap Return
check "the launcher starts an app" test -e "$run/launched"
settle

printf first | wl-copy >/dev/null 2>&1
sleep 1
printf second | wl-copy >/dev/null 2>&1
sleep 1
printf secret | wl-copy --sensitive >/dev/null 2>&1
sleep 1
msg toggle clipboard
settle
grim "$out/clipboard.png"
poke tap Down run "sleep 1" tap Return
pasted() { [ "$(wl-paste -n)" = "$1" ]; }
check "clipboard history, without secrets" pasted first
settle

"$TRAY_BIN" >"$out/tray.log" 2>&1 &
pids+=($!)
settle
grim "$out/bar.png"
poke move 17 627 press left release left
check "a tray icon can be clicked" says "$out/tray.log" activated
poke move 17 627 press right release right
settle
grim "$out/tray.png"
# The first line under the title.
poke move 100 592 press left release left
check "and has a menu" says "$out/tray.log" "clicked Open"
settle

notify-send --wait -A yes=Yes "Question" "Pick one" >"$out/notification.log" &
pids+=($!)
settle
grim "$out/notification.png"
poke move 155 676 press left release left
check "notification buttons" says "$out/notification.log" yes

if ! [[ $(river -version) = 0.5.* ]]; then
  check "one workspace in use" workspaces "HEADLESS-1: [1]"
  foot --config=/dev/null sh -c "sleep 1000" >/dev/null 2>&1 &
  pids+=($!)
  check "and an empty one after it" workspaces "HEADLESS-1: [1] 2"
  settle 1
  # Longest first: the pill of the one in front, then the round one.
  poke move 17 379 press left release left
  check "clicking a workspace goes there" workspaces "HEADLESS-1: 1 [2]"
fi

# What a KVM switch does. With the keyboard on a panel, so that copies get
# announced to it, and the shell too busy to notice until the mouse is gone
# again. Once is harmless, a few in a row lose track of the clipboard's ids
# (shell/patches/amane-keep-data-device.patch).
msg toggle session
settle
kill "$devices"
settle 1
for n in $(seq 6); do
  kill -STOP "$shell"
  poke move 640 "$((300 + n))"
  kill -CONT "$shell"
  settle 1
done
printf copied | wl-copy >/dev/null 2>&1
settle 2
check "survives unplugging the mouse" kill -0 "$shell"
check "and still answers" listening

# Nothing but a lock screen can end a lock, so a new shell has to bring one.
undrawn() { ! drawn; }
msg toggle session
settle 1
msg lock
settle
grim "$out/lock.png"
kill -KILL "$shell"
check "a locked screen stays locked without the shell" undrawn
"$SHELL_BIN" >"$out/shell2.log" 2>&1 &
shell=$!
pids+=("$shell")
for _ in $(seq 240); do
  drawn && break
  sleep 0.5
done
check "and gets its lock screen back with it" drawn
grim "$out/lock-again.png"

echo "$passed checks passed"
