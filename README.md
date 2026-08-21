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

### Arch Linux (empfohlen)

```bash
cd packaging/arch
makepkg -si
```

Installiert nach `/usr/bin/vooox`, den Sidecar nach `/usr/share/vooox/whisper_server/`.
Der Pfad ist über Versionen hinweg stabil — Tastenkürzel und Autostart zeigen dorthin
und müssen bei einem Update nicht angefasst werden. Ein Upgrade ist erneut
`makepkg -si`; `sudo pacman -R vooox` entfernt alles wieder.

Die Paketversion enthält den Git-Stand (`0.1.0.r72.9881ba2`), `pacman -Qi vooox` zeigt
also, welcher Commit installiert ist. Beim Bauen laufen die Unit-Tests mit.

Nicht im Paket enthalten sind faster-whisper und die CUDA-Wheels: die installiert der
Setup-Wizard beim ersten Start in ein User-venv unter `~/.local/share/vooox/venv`.
Deshalb ist das Paket ~2 MB groß und für CPU- und GPU-Nutzer identisch.

### AppImage

```bash
chmod +x vooox-x86_64.AppImage
./vooox-x86_64.AppImage
```

### Aus Source bauen

```bash
cargo build --release
./target/release/vooox
```

Build-Abhängigkeiten auf Arch: `gtk4`, `gtk4-layer-shell`, `alsa-lib`, `pkg-config`,
`cargo`. Ohne Installation findet das Binary den Sidecar relativ zum
Arbeitsverzeichnis — starte es also aus dem Repo-Wurzelverzeichnis, oder setze
`$VOOOX_SERVER` auf den Pfad von `server.py`.

Beim ersten Start führt der Wizard durch System-Check, venv-Setup (~600 MB), optionale
GPU-Installation und Modell-Auswahl.

### Tastenkürzel einrichten

Unter Wayland vergibt der Compositor die Tastenkürzel, nicht die Anwendung. Für niri in
`~/.config/niri/config.kdl` (oder der eingebundenen Keybind-Datei):

```kdl
binds {
    Ctrl+Shift+Space repeat=false { spawn "vooox" "--toggle"; }
}
```

`repeat=false` ist wichtig: niri wiederholt Binds beim Halten, sonst würde ein längerer
Druck die Aufnahme mehrfach starten und stoppen.

Den Block gibt es auch zum Kopieren in den Einstellungen unter „Tastenkürzel". Läuft
noch keine Instanz, startet der erste Druck vooox regulär.

### Autostart

Zwei Wege, beide unabhängig von der installierten Version — aber nimm nur einen, sonst
startet vooox doppelt:

- Haken in Einstellungen → Allgemein. Schreibt `~/.config/autostart/vooox.desktop`.
  Setzt eine aktive `xdg-desktop-autostart.target` in der Session voraus.
- Oder direkt in der niri-Konfiguration: `spawn-at-startup "vooox"`.

> **Hinweis:** Entwickelt und getestet unter **niri**. Vorausgesetzt werden `wlr-layer-shell`
> (für das Overlay), `wl-clipboard` (für die Zwischenablage — ein Wayland-Client darf die
> Selection sonst nur mit Fokus setzen, und das Overlay nimmt bewusst keinen) und
> Schreibrecht auf `/dev/uinput` (für Auto-Paste; systemd vergibt es beim Login per ACL).
> Andere wlroots-Compositoren sollten funktionieren, sind aber ungetestet; unter
> GNOME/KDE fehlt Layer-Shell. X11 wird nicht mehr unterstützt.

## Modelle

| Modell    | Größe   | Empfohlen für |
|-----------|---------|---------------|
| `tiny`    | 75 MB   | CPU, sehr schnell, geringere Qualität |
| `base`    | 145 MB  | CPU |
| `small`   | 480 MB  | CPU (Default) |
| `medium`  | 1.5 GB  | GPU |
| `large-v2`| 3 GB    | GPU |
| `large-v3`| 3 GB    | GPU, beste Qualität |

## GPU-Beschleunigung (optional)

Erkennt automatisch NVIDIA-GPUs mit Treiber ≥ 525. Installiert dann `nvidia-cublas-cu12` und `nvidia-cudnn-cu12` in das vooox-eigene venv — kein systemweiter CUDA-Toolkit-Install nötig. Umschaltbar über Settings → Whisper.

Der Sidecar lädt diese Bibliotheken beim Start selbst per `RTLD_GLOBAL` nach: CTranslate2
sucht sie über `dlopen` nach Soname, die pip-Wheels legen sie aber unter
`site-packages/nvidia/*/lib` ab — ein Pfad, den der Dynamic Linker nicht kennt.

## Tests

```bash
cargo test --bin vooox                                            # 26 Rust-Unittests
python3 -m pytest whisper_server/tests/test_server.py -q          # Sidecar-Tests
./target/debug/vooox --test-pipeline tests/fixtures/hello_de.wav  # Headless-E2E
```

Der Headless-Test braucht weder Wayland noch ein Display; das Modell wählt er über
`$VOOOX_MODEL` (Default `small`).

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
