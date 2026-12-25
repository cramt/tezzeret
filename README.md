# tezzeret

COSMIC's tiling, as a window manager for [river](https://codeberg.org/river/river).

Two crates, and a shell to go with them:

- **`crates/cosmic-tree`** is the tiling itself: a tree of windows, what every
  key and drop does to it, and where each window goes. No dependencies, no
  Wayland, windows are any `Copy + Eq` type. Use it in another compositor, or
  on another OS.
- **`crates/tezzeret`** is the window manager: monitors, workspaces, floating
  windows, tab bars, and river's protocols.
- **[`shell/`](shell/README.md)** is an optional bar, launcher, control center,
  notifications and lock screen, drawn on the GPU.

The behaviour comes from [`docs/cosmic-tiling-rules.md`](docs/cosmic-tiling-rules.md),
the [Tessellate](https://github.com/AndyEveritt/tessellate) project's write-up
of what cosmic-comp does. Every numbered case in it about tiling is a test, and
a test fails if one is missing. Quirks are copied, not fixed.

## Running it

Needs river 0.5 or newer. Panels that speak `ext-workspace-v1` (Noctalia, waybar,
Quickshell) show the workspaces and switch between them, but only on river 0.6,
which isn't out yet: `nix build .#river` is its main branch.

```sh
river -c tezzeret
```

Keyboard layout comes from `XKB_DEFAULT_LAYOUT` and friends. For settings, see
[`config.example.toml`](config.example.toml); `tezzeret --check` tells you what is
wrong with yours. The shortcuts are COSMIC's:

| Keys | |
| --- | --- |
| Super + arrows / hjkl | focus |
| Super + Shift + arrows | move, one step through the layout at a time |
| Super + U / I | select the group around, and back in |
| Super + S | stack / unstack |
| Super + O | turn a row into a column |
| Super + X, arrows, let go | swap |
| Super + R (+ Shift), arrows | resize outwards (inwards) |
| Super + G / Y | float this window / this whole workspace |
| Super + M / F11 | maximize / fullscreen |
| Super + 1…9, + Shift | go to workspace, take the window along |
| Super + drag | move; the middle of a window stacks, its sides split |
| Super + right drag | resize |

Tapping Super on its own does whatever `bindings.Super` says; COSMIC opens its
launcher there. It needs river 0.6, which says when a key nobody bound was
pressed, so Super + any other key never counts as a tap.

On a locked screen only the media keys (`XF86…`) do anything.

## What COSMIC has and this doesn't

- Animations for opening and closing windows. Windows do slide into place, and
  workspaces past each other (`animation_ms`, 200 by default, 0 for none).
- Minimizing.
- Swapping (Super+X) with a window on another monitor.
- Snapping floating windows to halves with Super+Shift+arrows.
- Dragging the gap between two windows (Super + right drag does it).

## Developing

```sh
cargo test        # the rules
dev/e2e.sh        # a real, headless river: key presses, drags, a panel, a lock screen
nix flake check   # all of it
```

MIT, except for two files that aren't part of anything built:
`docs/cosmic-tiling-rules.md` is Tessellate's, and the case table in
`crates/cosmic-tree/tests/rules/main.rs` is copied from it, so both are
GPL-2.0-or-later (`LICENSES/`). `cosmic-tree` was written from that description
of the behaviour, not from cosmic-comp's code; keep it that way when changing it.
