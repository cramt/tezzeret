#!/usr/bin/env bash
# Runs tezzeret in a headless river with two 1280x720 outputs, opens terminals,
# presses real keys and drags with a real pointer, and checks where every
# window ends up. Needs river, foot, grim and wlr-randr (`nix develop`).
# River 0.5 can't tell panels about workspaces or that a key was typed, so there
# those checks and the Super tap's are skipped.
#
# dev/e2e.sh [DIR]   screenshots and logs go to DIR
set -euo pipefail

cd "$(dirname "$0")/.."
if [ -z "${TEZZERET_BIN:-}" ]; then
  cargo build --quiet --all-targets
  TEZZERET_BIN=target/debug/tezzeret POKE_BIN=target/debug/examples/poke
  PANEL_BIN=target/debug/examples/panel LOCKER_BIN=target/debug/examples/locker
fi
TEZZERET_BIN=$(realpath "$TEZZERET_BIN") POKE_BIN=$(realpath "$POKE_BIN")
PANEL_BIN=$(realpath "$PANEL_BIN") LOCKER_BIN=$(realpath "$LOCKER_BIN")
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
export XDG_RUNTIME_DIR=$run
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=2 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export RUST_LOG=tezzeret=debug NO_COLOR=1

# No gaps or borders keeps the numbers below round.
cat >"$run/config.toml" <<C
gaps = { outer = 0, inner = 0 }
theme.active_hint = 0
bindings.Super = "spawn sh -c 'echo >>$run/taps'"
C
river -no-xwayland -c "exec $TEZZERET_BIN --config $run/config.toml 2>$out/tezzeret.log" 2>"$out/river.log" &
pids+=($!)
for _ in $(seq 100); do
  [ -S "$run/wayland-1" ] && break
  sleep 0.1
done
export WAYLAND_DISPLAY=wayland-1

poke() { timeout 30 "$POKE_BIN" "$@"; }

scene() { grep -o 'scene: .*' "$out/tezzeret.log" | tail -1 | cut -c8-; }

# HEADLESS-2 is the one on the left.
passed=0
# expect NAME SCENE: waits for the last logged scene to be this one.
expect() {
  for _ in $(seq 50); do
    if [ "$(scene)" = "$2" ]; then
      grim "$out/$(printf %02d $passed)-${1// /-}.png"
      passed=$((passed + 1))
      echo "ok    $1"
      return
    fi
    sleep 0.1
  done
  printf 'FAIL  %s\n  want: %s\n  got:  %s\n' "$1" "$2" "$(scene)"
  tail -5 "$out/tezzeret.log" | grep -v DEBUG || true
  exit 1
}
case $(river -version) in
  0.5.*) workspaces=false ;;
  *) workspaces=true ;;
esac
newer=$workspaces
# panel NAME WORKSPACES: the same for what a panel gets to see.
panel() {
  $workspaces || return 0
  local got
  for _ in $(seq 50); do
    got=$("$PANEL_BIN")
    if [ "$got" = "$2" ]; then
      passed=$((passed + 1))
      echo "ok    $1"
      return
    fi
    sleep 0.1
  done
  printf 'FAIL  %s\n  want: %s\n  got:  %s\n' "$1" "$2" "$got"
  exit 1
}
# until_ok NAME COMMAND...
until_ok() {
  for _ in $(seq 50); do
    if "${@:2}"; then
      passed=$((passed + 1))
      echo "ok    $1"
      return
    fi
    sleep 0.1
  done
  echo "FAIL  $1"
  exit 1
}
term() {
  foot --config=/dev/null -T "$1" sh -c "echo; echo '  $1'; exec sleep 1000" </dev/null >/dev/null 2>&1 &
  pids+=($!)
}
key() { # key Super Shift Left
  local down=() up=() last=${!#}
  for k in "${@:1:$#-1}"; do down+=(down "$k") up=(up "$k" "${up[@]}"); done
  poke "${down[@]}" tap "$last" "${up[@]}"
}

poke move 100 100
term A
expect "one window" "A* 0,0 1280x720 | focus A"
taps() { [ "$(cat "$run/taps" 2>/dev/null | wc -l)" = "$1" ]; }
if $newer; then
  key Super
  until_ok "tapping Super" taps 1
  # River ignores virtual keyboards when saying something was typed, so only
  # the keys tezzeret sees itself can be checked here: a binding, a modifier.
  key Super Shift Up
  key Super Shift
  key Super
  until_ok "but not Super with something else" taps 2
fi
term B
expect "two windows" "A 0,0 640x720 | B* 640,0 640x720 | focus B"
term C
expect "splits the longer side" "A 0,0 640x720 | B 640,0 640x360 | C* 640,360 640x360 | focus C"

key Super Shift Left
expect "sideways out of a column stays local" "A 0,0 640x720 | B 960,0 320x720 | C* 640,0 320x720 | focus C"
key Super Shift Left
expect "then level with everything" "A 0,0 427x720 | B 854,0 426x720 | C* 427,0 427x720 | focus C"

key Super Shift Up
expect "above the row" "A 0,360 640x360 | B 640,360 640x360 | C* 0,0 1280x360 | focus C"
key Super Shift Right
expect "beside it" "A 0,0 320x720 | B 320,0 320x720 | C* 640,0 640x720 | focus C"
key Super Shift Right
expect "onto the other monitor" "A 0,0 640x720 | B 640,0 640x720 | C* 1280,0 1280x720 | focus C"
key Super Shift Left
expect "and back in on that side" "A 0,0 320x720 | B 320,0 320x720 | C* 640,0 640x720 | focus C"

key Super s
expect "a stack of one" "A 0,0 320x720 | B 320,0 320x720 | C*[C] 640,24 640x696 | focus C"
term D
expect "new windows join it" "A 0,0 320x720 | B 320,0 320x720 | D*[C D] 640,24 640x696 | focus D"
poke move 700 10 press left release left
expect "clicking a tab" "A 0,0 320x720 | B 320,0 320x720 | C*[C D] 640,24 640x696 | focus C"
key Super Shift Up
expect "up and out of the stack" "A 0,0 320x720 | B 320,0 320x720 | C* 640,0 640x360 | D[D] 640,384 640x336 | focus C"
key Super Shift Down
expect "and in again at the end" "A 0,0 320x720 | B 320,0 320x720 | C*[D C] 640,24 640x696 | focus C"

key Super u
expect "selecting the stack" "A 0,0 320x720 | B 320,0 320x720 | C*[D C] 640,24 640x696 | focus nothing"
key Super i
expect "and back" "A 0,0 320x720 | B 320,0 320x720 | C*[D C] 640,24 640x696 | focus C"

poke move 1200 10 press left move 1100 100 move 660 300 sleep 200 move 480 300 sleep 200 move 481 301 \
  release left
expect "a tab dragged onto a window" "A 0,0 320x720 | C*[B C] 320,24 320x696 | D[D] 640,24 640x696 | focus C"

poke move 500 400 down Super press left move 520 400 sleep 550 move 1900 400 sleep 200 move 1901 400 \
  release left up Super
expect "a whole stack to the other monitor" "A 0,0 640x720 | C*[B C] 1280,24 1280x696 | D[D] 640,24 640x696 | focus C"

poke move 100 300 press left release left
expect "click to focus" "A* 0,0 640x720 | C[B C] 1280,24 1280x696 | D[D] 640,24 640x696 | focus A"
poke move 600 300 down Super press right move 700 300 release right up Super
expect "dragging a split" "A* 0,0 740x720 | C[B C] 1280,24 1280x696 | D[D] 740,24 540x696 | focus A"

R="C[B C] 1280,24 1280x696" # the other monitor, left alone from here on
poke down Super down x tap Right up x up Super
expect "a tab swaps alone" "A*[A] 740,24 540x696 | $R | D 0,0 740x720 | focus A"

poke down Super down r down Right up Right up r up Super
expect "no edge there to resize" "A*[A] 740,24 540x696 | $R | D 0,0 740x720 | focus A"
poke down Super down r down Left up Left up r up Super
expect "one step of resizing" "A*[A] 728,24 552x696 | $R | D 0,0 728x720 | focus A"
poke down Super down r down Left sleep 1500 up Left up r up Super
expect "holding it, down to the minimum" "A*[A] 360,24 920x696 | $R | D 0,0 360x720 | focus A"

key Super g
expect "floating" "A* floating 256,144 768x432 | $R | D 0,0 1280x720 | focus A"
poke move 600 300 down Super press left move 700 350 release left up Super
expect "moving a floating window" "A* floating 356,194 768x432 | $R | D 0,0 1280x720 | focus A"
key Super g
expect "tiled again" "A* 640,0 640x720 | $R | D 0,0 640x720 | focus A"

key Super F11
expect "fullscreen" "A fullscreen | $R | focus A"
key Super F11
expect "not fullscreen" "A* 640,0 640x720 | $R | D 0,0 640x720 | focus A"

key Super Shift Down
expect "below first" "A* 0,360 1280x360 | $R | D 0,0 1280x360 | focus A"
key Super Shift Down
expect "then to the next workspace" "A* 0,0 1280x720 | $R | focus A"
panel "panels see it" "HEADLESS-1: [1] 2 | HEADLESS-2: 1 [2] 3"
if $workspaces; then
  "$PANEL_BIN" HEADLESS-2 3
  expect "clicking an empty workspace in one" "$R | focus nothing"
  panel "which is the one now" "HEADLESS-1: [1] 2 | HEADLESS-2: 1 2 [3]"
  "$PANEL_BIN" HEADLESS-2 2
  expect "and back again" "A* 0,0 1280x720 | $R | focus A"
fi
key Super Up
expect "and look back" "$R | D* 0,0 1280x720 | focus D"
key Super q
expect "closing the last one" "$R | focus nothing"
key Super Down
expect "empty workspaces go away" "A* 0,0 1280x720 | $R | focus A"
key Super Up
expect "nothing left above" "A* 0,0 1280x720 | $R | focus A"
panel "panels lost it too" "HEADLESS-1: [1] 2 | HEADLESS-2: [1] 2"

# Writes down what is typed into it.
foot --config=/dev/null -T E sh -c "while read -r line; do echo \"\$line\" >>$run/typed; done" \
  </dev/null >/dev/null 2>&1 &
pids+=($!)
expect "somewhere to type" "A 0,0 640x720 | $R | E* 640,0 640x720 | focus E"
# The keyboard is plugged in for each poke, and apps take a moment to notice.
enter() { poke sleep 300 tap "$1" tap Return; }
typed() { [ "$(cat "$run/typed" 2>/dev/null)" = "$1" ]; }
enter s
until_ok "typing" typed s
coproc LOCKER { exec "$LOCKER_BIN"; }
read -r _ <&"${LOCKER[0]}" # "locked"
key Super g
key Super q
enter x
locker=$LOCKER_PID
exec {LOCKER[1]}>&-
wait "$locker"
expect "shortcuts do nothing on a locked screen" "A 0,0 640x720 | $R | E* 640,0 640x720 | focus E"
enter t
until_ok "typing after unlocking" typed $'s\nt'

wlr-randr --output HEADLESS-1 --off
expect "windows survive their monitor" "A 0,0 640x720 | E* 640,0 640x720 | focus E"
panel "and so does their workspace" "HEADLESS-2: [1] 2 3"
key Super 2
expect "over here" "C*[B C] 0,24 1280x696 | focus C"
wlr-randr --output HEADLESS-1 --on
panel "a monitor comes back" "HEADLESS-1: [1] | HEADLESS-2: 1 [2] 3"

if grep -v DEBUG "$out/tezzeret.log" | grep -E 'WARN|ERROR|panicked'; then exit 1; fi
echo "$passed checks passed, screenshots in $out"
