<p align="center">
  <img src="vooox.gif" alt="vooox demo" width="228" height="66"/>
</p>

# vooox

[![Cargo Audit](https://github.com/dnl-re/vooox/actions/workflows/security.yml/badge.svg?branch=master)](https://github.com/dnl-re/vooox/actions/workflows/security.yml)
[![Python Audit](https://github.com/dnl-re/vooox/actions/workflows/python-security.yml/badge.svg?branch=master)](https://github.com/dnl-re/vooox/actions/workflows/python-security.yml)

Lokale Speech-to-Text-Desktop-App für Linux/Wayland. Tastenkürzel drücken, sprechen, nochmal drücken — der transkribierte Text wird direkt ins fokussierte Fenster eingefügt. Alles läuft offline auf dem eigenen Rechner.

## Features

- **Toggle-Aufnahme** über ein Tastenkürzel des Compositors (`vooox --toggle`)
- **faster-whisper** (CTranslate2) als Engine — CPU oder optional CUDA-GPU
- **CrispASR** für Cohere Transcribe 2 und Nano als lokale GGUF-Modelle
- **Modellwechsel** per Tray oder Einstellungen
- **Kompaktes Aufnahme-Overlay** mit einer Vorschau für Whisper und CrispASR. Die Vorschau ist standardmäßig aktiv und unter **Einstellungen → Allgemein** abschaltbar.
- **Pause und Fortsetzen** per Mausklick auf den roten Aufnahmepunkt; das gewohnte Tastenkürzel beendet auch ein pausiertes Diktat.
- **Wiederherstellung** unterbrochener Aufnahmen als Text nach einem Neustart.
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
└── ASR-Thread         — startet den gewählten lokalen Prozess
    ├── faster-whisper — WebSocket zum Python-Sidecar, liefert Segmente
    └── CrispASR       — HTTP auf Loopback, liefert das fertige Transkript
```

Config: `~/.config/vooox/config.toml`
Verlauf: `~/.local/share/vooox/history.jsonl`

Nach dem Diktat zeigen Overlay und Verlauf die Wartezeit ab Aufnahmestopp an. Sie endet mit dem Senden des Einfügekürzels oder beim reinen Kopieren mit der Übergabe an die Zwischenablage. Pro neuem Verlaufseintrag speichert Vooox lokal die Aufnahmedauer (`recording_ms`), die Zeit vom Stopp bis zum fertigen Text (`text_ready_ms`) und die Zeit vom Stopp bis zur Übergabe (`handoff_ms`).
Während der Aufnahme sichert Vooox etwa alle fünf Sekunden Audio unter `$XDG_DATA_HOME/vooox/recovery/` (standardmäßig `~/.local/share/vooox/recovery/`). Nach einem Absturz werden die gesicherten Abschnitte beim nächsten Start transkribiert und als begrenzte Vorschau angezeigt. Der vollständige Text kann kopiert oder das Diktat verworfen werden. Die letzten noch nicht gesicherten Sekunden können verloren gehen. Nach erfolgreicher Speicherung des Textes im Verlauf wird die Audiosicherung gelöscht; bei Fehlern bleibt sie erhalten. Die Dateien sind nur für den eigenen Benutzer zugänglich.

venv: `~/.local/share/vooox/venv/`
Whisper-Modelle: `~/.cache/huggingface/hub/`

CrispASR-Modelle: `$XDG_DATA_HOME/vooox/models/` (Standard `~/.local/share/vooox/models/`)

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

Entwicklungspakete enthalten den Git-Stand (z. B. `0.2.0.r91.abcdef0`), `pacman -Qi vooox` zeigt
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

### Cohere Transcribe 2 mit CrispASR

1. Öffne **Einstellungen → Modelle** und wähle Cohere Transcribe 2 oder Nano.
2. Klicke **Herunterladen und verwenden**. Vooox lädt die getestete CrispASR-CUDA-Laufzeit und das gewählte Modell herunter, prüft beide und speichert sie dauerhaft unter `$XDG_DATA_HOME/vooox/` (standardmäßig `~/.local/share/vooox/`).
3. Nach erfolgreicher Einrichtung wird das Modell aktiviert. Ein bereits heruntergeladenes Modell lässt sich über **Modell verwenden** oder im Tray aktivieren. Wenn die Vorschau aktiv ist, aktualisiert Vooox sie während der Aufnahme regelmäßig. Nach dem Aufnahmeende wird die vollständige Aufnahme erneut transkribiert.

Beispiel für einen Test mit dem entpackten Binary und einer WAV-Datei aus dem Repo:

```fish
env VOOOX_CRISPASR=/absoluter/pfad/zu/crispasr ./target/debug/vooox --test-pipeline tests/fixtures/hello_de.wav cohere-transcribe-2-q8_0
```

Der Test speichert die Modellauswahl nicht. Für die GUI startest du dasselbe Vooox-Binary mit `VOOOX_CRISPASR` ohne `--test-pipeline`. Beende vorher eine eventuell laufende Vooox-Instanz, damit der Aufruf das neue Binary startet.

## GPU-Beschleunigung für faster-whisper (optional)

Erkennt automatisch NVIDIA-GPUs mit Treiber ≥ 525. Installiert dann `nvidia-cublas-cu12` und `nvidia-cudnn-cu12` in das vooox-eigene venv — kein systemweiter CUDA-Toolkit-Install nötig. Umschaltbar über **Einstellungen → Modelle**.

Der Sidecar lädt diese Bibliotheken beim Start selbst per `RTLD_GLOBAL` nach: CTranslate2
sucht sie über `dlopen` nach Soname, die pip-Wheels legen sie aber unter
`site-packages/nvidia/*/lib` ab — ein Pfad, den der Dynamic Linker nicht kennt.

## Tests

```bash
cargo test --bin vooox                                            # 26 Rust-Unittests
python3 -m pytest whisper_server/tests/test_server.py -q          # Sidecar-Tests
./target/debug/vooox --test-pipeline tests/fixtures/hello_de.wav  # Headless-E2E
```

Der Headless-Test läuft ohne Wayland. Er verwendet das in Vooox gespeicherte Modell.
Das optionale Argument nach der WAV-Datei hat Vorrang vor `VOOOX_MODEL` und der gespeicherten Auswahl.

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


## Python-Abhängigkeiten aktualisieren

Whisper und die optionalen CUDA-Wheels werden aus den in `whisper_server/requirements.txt` und `whisper_server/requirements-cuda.txt` festgelegten Versionen installiert. Der Installer verwendet ausschließlich Wheels und prüft deren SHA-256-Hashes; vorhandene Pakete werden bei einer erneuten Einrichtung ersetzt. Die Listen sind in das Binary eingebettet und werden daher auch in Paketen und AppImages verwendet. Bereits eingerichtete Umgebungen werden beim Update nicht nachträglich geprüft oder verändert.

Zum Aktualisieren die direkten und indirekten Abhängigkeiten sowie ihre Hashes aus vertrauenswürdigen Quellen prüfen, die Listen gemeinsam ändern und anschließend die Installation in einer frischen Linux-Umgebung testen. Nicht geprüfte neue Versionen werden nicht automatisch übernommen. Die Hashes schützen nur, solange die Listen und ihre Quellen vertrauenswürdig sind. Der Lockstand wurde mit Python 3.14 auf Linux x86_64 getestet; für andere Python-Versionen müssen passende Wheels verfügbar sein.

## Prüfung von Abhängigkeiten

Der Workflow `Rust dependency audit` prüft `Cargo.lock` bei Pushes und Pull Requests mit `cargo-audit` gegen die aktuelle RustSec-Datenbank. Der Workflow `Python dependency audit` prüft die festgeschriebenen Whisper- und CUDA-Abhängigkeiten mit `pip-audit` auf bekannte Sicherheitslücken. Beide laufen auch wöchentlich; ein Release wird erst nach erfolgreichen Prüfungen gebaut und veröffentlicht. Bekannte Schwachstellen lassen die Prüfung fehlschlagen; Hinweise auf ungepflegte Pakete bleiben als Warnungen sichtbar. Die Checks ersetzen keine vollständige Sicherheitsprüfung und prüfen weder bestehende Python-Umgebungen noch Systempakete.

Lokal kann mit installierten `cargo-audit` und `pip-audit` geprüft werden:

```fish
cargo audit
pip-audit --disable-pip --require-hashes --strict -r whisper_server/requirements.txt -r whisper_server/requirements-cuda.txt
```

## Versionen und Releases

Nutzerrelevante Änderungen stehen in [CHANGELOG.md](CHANGELOG.md). Während der
0.x-Entwicklung erhöhen Fehlerkorrekturen die Patch-Version und neue Funktionen
oder größere Änderungen die Minor-Version. Inkompatible Änderungen werden im
Changelog ausdrücklich beschrieben.

Für ein Release:

1. Version in `Cargo.toml` und `Cargo.lock` aktualisieren und den Abschnitt
   „Noch nicht veröffentlicht“ im Changelog mit Version und Datum abschließen.
2. Änderungen committen und den Commit mit `v<version>` taggen.
3. Commit und Tag nach GitHub pushen. Der Release-Workflow baut und testet das
   Arch-Paket in einem Arch-Linux-Container und veröffentlicht es zusammen mit
   SHA-256-Prüfsumme und Changelog-Auszug im GitHub Release.
4. Den Workflow und die Release-Dateien auf GitHub prüfen.

Der Workflow kann über **Actions → Build and publish release → Run workflow**
mit einem bestehenden Versionstag ohne Veröffentlichung getestet werden. Das
Testpaket ist danach als Workflow-Artefakt verfügbar.

Entwicklungspakete tragen zusätzlich Commit-Zahl und Hash. Releases werden nach
der Veröffentlichung nicht nachträglich verändert.
