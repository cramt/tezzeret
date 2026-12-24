# tezzeret-shell

A desktop shell for [tezzeret](../README.md): a bar on the left edge, launcher,
emoji picker, clipboard history, control center, tray, notifications, volume
pop-ups and a lock screen. Laid out like [Noctalia](https://github.com/noctalia-dev/noctalia),
written in Rust and drawn on the GPU with [Amane](https://github.com/MystiaFin/amane).

It needs layer-shell from the compositor. Workspaces (`ext-workspace-v1`), the
focused window (`wlr-foreign-toplevel-management`) and clipboard history
(`ext-data-control-v1`) show up if the compositor has them; river 0.6 has all
three. Audio is PulseAudio or PipeWire's stand-in, Wi-Fi is NetworkManager.

```sh
nix run .#tezzeret-shell
tezzeret-shell --help
```

Keys come from the compositor, which runs `tezzeret-shell msg …`:

```toml
[bindings]
"Super+d" = "spawn tezzeret-shell msg toggle launcher"
"Super+v" = "spawn tezzeret-shell msg toggle clipboard"
"XF86AudioRaiseVolume" = "spawn tezzeret-shell msg volume up"
```

Colours, fonts, the wallpaper behind the lock screen and a few commands are in
`~/.config/tezzeret/shell.toml`; [`config.example.toml`](config.example.toml)
has all of it with the defaults. `tezzeret-shell --check` checks yours.

What password managers mark as secret stays out of the clipboard history. The
history is only in memory, and pictures in it are in `$XDG_RUNTIME_DIR`.

## Not there

- Weather, night light, power profiles, caffeine and a settings window, which
  Noctalia has.
- Asking for a Wi-Fi password: new networks open `nmtui`.
- Polkit prompts. Run an agent next to it.
- Recovering from a lost GPU. Amane exits then, so have something restart it.

## Developing

```sh
nix develop .#shell   # cargo gets Amane with patches/ applied from here
cd shell && cargo test
```

`dev/shell-e2e.sh` uses the whole thing in a headless river; `nix flake check`
runs it. The first frame builds shaders, which takes seconds in software.
