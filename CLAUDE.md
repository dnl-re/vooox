# vooox

Local speech-to-text desktop app for Linux/Wayland (niri). A compositor keybind runs `vooox --toggle` to start recording, again to stop — the transcript is pasted into the focused window.

## Architecture

```
Rust binary (vooox)
├── GTK4 UI thread     — settings window, layer-shell overlay, tray
├── Audio thread       — cpal microphone capture
├── layer_window.rs    — wlr-layer-shell overlay, anchored bottom-center
├── paste.rs           — uinput virtual keyboard + niri IPC target detection
└── WhisperClient      — WebSocket client to the Python sidecar

Python sidecar (whisper_server/server.py)
└── WebSocket server   — faster-whisper, streams segments as they arrive
```

The sidecar is started as a subprocess; it prints `VOOOX_PORT=XXXX` on stdout when ready.

There is no key listener. `Application` runs with `HANDLES_COMMAND_LINE`, so a second
`vooox --toggle` process forwards the command to the running instance over the app's
D-Bus name and exits.

Config: `~/.config/vooox/config.toml`  
History: `~/.local/share/vooox/history.jsonl`

## Build & run

```bash
cargo build
./target/debug/vooox          # run from the repo root — see sidecar lookup below
```

Installed builds come from `packaging/arch/PKGBUILD` (`makepkg -si`), which puts the
binary at `/usr/bin/vooox` and the sidecar at `/usr/share/vooox/whisper_server/`. The
stable path is the point: the compositor keybind and the autostart entry reference it
and survive upgrades.

`sidecar.rs` locates `server.py` in this order: `$VOOOX_SERVER`, `whisper_server/` under
the cwd (dev), `<exe>/../whisper_server` (AppImage), `<exe>/../share/vooox/…` (prefix
installs), `/usr/share/vooox/…` (package). Running the dev binary from another directory
without `$VOOOX_SERVER` therefore fails to start the sidecar.

## Test commands

```bash
cargo test --bin vooox                                     # 26 Rust unit tests
python3 -m pytest whisper_server/tests/test_server.py -q  # 7 Python sidecar tests (needs pytest in the venv)
./target/debug/vooox --test-pipeline tests/fixtures/hello_de.wav  # headless E2E
```

## Crate API gotchas

| Crate | Version | Gotcha |
|---|---|---|
| `gtk4` | 0.11 | Needs `libgtk-4-dev`; `set_accept_focus` is GTK3 — use `set_focusable(false)` |
| `cpal` | 0.17 | `SampleRate` is `pub type SampleRate = u32` — no `.0` field |
| `evdev` | 0.13 | Key type is `KeyCode`, not `Key`; build events via `KeyEvent::new(KeyCode::…, 1).into()` |
| `gtk4-layer-shell` | 0.8 | Methods come from the `LayerShell` trait on `Window`; call `init_layer_shell()` before the first `present()` |
| `ksni` | 0.3 | Use `features = ["blocking","tokio"]`; call `tray.spawn()` via `TrayMethods` trait |
| `glib` | 0.22 | Needs explicit `glib = "0.22"` dependency even though gtk4 re-exports it |
| `tokio-tungstenite` | 0.29 | `WebSocketConfig` is `#[non_exhaustive]` — use `Default::default()` then set fields |


## Audio device

On PipeWire systems select **"PulseAudio / PipeWire"** in Settings → Mikrofon.
This follows whatever input device is set in the system sound settings.

## Wayland notes

- The panel is a layer surface with `keyboard-interactivity=none`, so it never takes
  focus. That is what makes auto-paste land in the right window — there is nothing to
  refocus afterwards.
- Auto-paste target detection uses `niri msg -j focused-window` (`app_id`), replacing
  the old `xprop WM_CLASS` lookup.
- The clipboard goes through `wl-copy`/`wl-paste`, not GTK: a Wayland client may only
  set the selection while focused, so GTK's clipboard silently drops the transcript from
  an unfocused overlay. There is a 150 ms gap between setting it and pressing paste so
  the compositor can hand over selection ownership.
- The sidecar gets `PR_SET_PDEATHSIG` — orphaned sidecars hold GPU memory and make the
  next start fail with CUDA OOM.
- The GlobalShortcuts and RemoteDesktop portals do **not** work under niri
  (`xdg-desktop-portal-gnome` needs Mutter interfaces niri doesn't provide). Don't
  reach for them — see `docs/wayland-requirements.md` for the measurements.

## Regenerate test fixtures

```bash
python3 tests/gen_fixtures.py   # requires espeak-ng
```

## Release conventions

Follow the release conventions in AGENTS.md.
