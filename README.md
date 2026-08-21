<p align="center">
  <img src="vooox.gif" alt="vooox demo" width="228" height="66"/>
</p>

# vooox

Lokale Speech-to-Text-Desktop-App für Linux/Wayland. Tastenkürzel drücken, sprechen, nochmal drücken — der transkribierte Text wird direkt ins fokussierte Fenster eingefügt. Alles läuft offline auf dem eigenen Rechner.

## Features

- **Toggle-Aufnahme** über ein Tastenkürzel des Compositors (`vooox --toggle`)
- **faster-whisper** (CTranslate2) als Engine — CPU oder optional CUDA-GPU
- **Streaming**: Segmente erscheinen im Overlay sobald Whisper sie liefert
- **Auto-Paste** ins fokussierte Fenster mit Clipboard-Restore
- **Text-Injection** über eine virtuelle Tastatur auf `/dev/uinput` — kein Root, kein Daemon
- **Zwischenablage über `wlr-data-control`** (`wl-copy`), funktioniert ohne Fenster-Fokus
- **Overlay ohne Fokusklau** per `wlr-layer-shell`: das Zielfenster behält die Tastatur
- **First-Run-Setup-Wizard**: System-Check, isoliertes Python-venv, optionale GPU-Pakete, Modell-Auswahl
- **Settings-UI** mit Live-Mikrofon-Pegel, Modell-Download/Löschen, GPU-Status, kopierbarem niri-Keybind
- **Tray-Icon** und Verlauf der letzten 50 Transkriptionen (JSONL)
- **AppImage**-Distribution (~3 MB Binary, Python-Welt wird User-lokal aufgebaut)

## Architektur

```
Rust-Binary (vooox)
├── GTK4 UI-Thread     — Settings, Overlay-Pille, Tray
├── Audio-Thread       — cpal-Mikrofon-Capture
├── layer_window.rs    — Layer-Shell-Overlay, unten mittig verankert
├── paste.rs           — uinput-Tastatur + Zielfenster über niri-IPC
└── WhisperClient      — WebSocket zum Python-Sidecar

Python-Sidecar (whisper_server/server.py)
└── WebSocket-Server   — faster-whisper, streamt Segmente
```

Config: `~/.config/vooox/config.toml`
Verlauf: `~/.local/share/vooox/history.jsonl`
venv: `~/.local/share/vooox/venv/`
Modelle: `~/.cache/huggingface/hub/`

## Installation

### AppImage (empfohlen)

```bash
chmod +x vooox-x86_64.AppImage
./vooox-x86_64.AppImage
```

Beim ersten Start führt der Wizard durch System-Check, venv-Setup (~600 MB), optionale GPU-Installation und Modell-Auswahl.

### Tastenkürzel einrichten

Unter Wayland vergibt der Compositor die Tastenkürzel. Für niri in `~/.config/niri/config.kdl`:

```kdl
binds {
    Mod+Shift+Space { spawn "vooox" "--toggle"; }
}
```

Den Block gibt es auch zum Kopieren in den Einstellungen unter „Tastenkürzel".

> **Hinweis:** Entwickelt und getestet unter **niri**. Vorausgesetzt werden `wlr-layer-shell`
> (für das Overlay), `wl-clipboard` (für die Zwischenablage — ein Wayland-Client darf die
> Selection sonst nur mit Fokus setzen, und das Overlay nimmt bewusst keinen) und
> Schreibrecht auf `/dev/uinput` (für Auto-Paste; systemd vergibt es beim Login per ACL). Andere wlroots-Compositoren sollten funktionieren, sind aber
> ungetestet; unter GNOME/KDE fehlt Layer-Shell. X11 wird nicht mehr unterstützt.

### Aus Source bauen

```bash
sudo apt install libgtk-4-dev libayatana-appindicator3-dev pkg-config
cargo build --release
./target/release/vooox
```

## Modelle

| Modell    | Größe   | Empfohlen für |
|-----------|---------|---------------|
| `tiny`    | 75 MB   | CPU, sehr schnell, geringere Qualität |
| `base`    | 145 MB  | CPU |
| `small`   | 480 MB  | CPU (Default) |
| `medium`  | 1.5 GB  | GPU |
| `large-v3`| 3 GB    | GPU, beste Qualität |

## GPU-Beschleunigung (optional)

Erkennt automatisch NVIDIA-GPUs mit Treiber ≥ 525. Installiert dann `nvidia-cublas-cu12` und `nvidia-cudnn-cu12` in das vooox-eigene venv — kein systemweiter CUDA-Toolkit-Install nötig. Umschaltbar über Settings → Whisper.

## Tests

```bash
cargo test --bin vooox                                            # Rust-Unittests
python3 -m pytest whisper_server/tests/test_server.py -q          # Sidecar-Tests
./target/debug/vooox --test-pipeline tests/fixtures/hello_de.wav  # Headless-E2E
```

## AppImage bauen

```bash
./packaging/build_appimage.sh
# → dist/vooox-x86_64.AppImage
```

## Backlog

Tasks und offene Themen werden mit [backlog.md](https://github.com/MrLesk/Backlog.md) verwaltet:

```bash
backlog task list --plain
backlog board
```

## Lizenz

MIT — siehe [LICENSE](LICENSE).
