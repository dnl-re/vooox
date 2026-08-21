# vooox — Anforderungen für die Wayland-Version

Stand: 2026-08-21. Abgeleitet aus dem bestehenden X11-Code (Ist-Verhalten) plus den
Einschränkungen, die Wayland-Protokolle setzen.

---

## 0. Scope-Entscheidung

Kein vollständiger Rewrite. Von ~11.300 Zeilen Rust sind rund 85 % plattformneutral:
Audio-Capture (cpal/PipeWire), Sidecar-Lifecycle, WebSocket-Protokoll, Whisper-Client,
History, Config, Settings-UI, Setup-Wizard, Tray, Modell-Verwaltung und die gesamte
GTK4-Widget-Struktur des Panels laufen unter Wayland unverändert.

Ersetzt oder entfernt wird:

| Komponente | Zeilen | Schicksal |
|---|---|---|
| `src/x11_window.rs` | 220 | entfällt vollständig |
| `src/shortcuts.rs` (rdev-Listener + Parser) | 219 | entfällt vollständig, `rdev` fliegt aus `Cargo.toml` |
| `src/window_state.rs` | 58 | entfällt (Position nicht setzbar) |
| Fokus-/Paste-Logik in `dictation_panel.rs` | ~150 | neu (uinput statt xdotool) |
| Positionierungs-Logik in `dictation_panel.rs` | ~60 | neu (Layer-Shell) |

Das ist eine Portierung mit neuem Interaktionsmodell, kein Neubau. Ein Rewrite würde
funktionierenden, getesteten Code (31 Tests) wegwerfen, ohne ein Problem zu lösen.

Da X11 nicht mehr gebraucht wird: **keine Plattform-Abstraktion einziehen.** Kein Trait,
kein Dual-Backend, kein Runtime-Dispatch. X11-Pfade ersatzlos löschen. Das ist deutlich
weniger Arbeit und weniger Code als die im ersten Entwurf skizzierte Zwei-Backend-Lösung.

---

## 1. Zielplattform: niri (verifiziert am 2026-08-21)

Zielsystem ist **niri 26.04** auf CachyOS, `XDG_SESSION_TYPE=wayland`,
`XDG_CURRENT_DESKTOP=niri`. Alles Folgende ist gegen dieses laufende System geprüft,
nicht aus Dokumentation abgeleitet. Ergebnisse:

| Fähigkeit | Status | Nachweis |
|---|---|---|
| `wlr-layer-shell` | **verfügbar** | `niri msg layers` zeigt aktive Surfaces auf Background/Top; `keyboard-interactivity` wird pro Surface geführt |
| `gtk4-layer-shell` (C-Lib) | **im Repo** | `cachyos-extra-v3/gtk4-layer-shell 1.3.0` |
| Rust-Crate `gtk4-layer-shell` 0.8.1 | **kompatibel** | verlangt `gtk4 ^0.11`, `glib ^0.22` — exakt die Versionen aus `Cargo.toml` |
| Portal `GlobalShortcuts` — Session | funktioniert | `CreateSession` → Response 0 |
| Portal `GlobalShortcuts` — Binden | **funktioniert nicht** | `BindShortcuts` → Response 2, sofort, ohne Dialog (zweimal reproduziert, mit und ohne `preferred_trigger`) |
| Portal `RemoteDesktop` | **funktioniert nicht** | `CreateSession` → Response 2; `org.gnome.Mutter.RemoteDesktop` fehlt auf dem Bus |
| Selection ohne Fokus setzbar (GTK-Clipboard) | **nein** | Transkript kam nie in der Zwischenablage an; `wl_data_device.set_selection` braucht ein Input-Serial |
| `wlr-data-control` (wl-copy) ohne Fokus | **ja** | `wl-copy`/`wl-paste`-Roundtrip erfolgreich, Overlay ohne Fokus |
| niri-IPC liefert `app_id` des fokussierten Fensters | **ja** | `niri msg -j focused-window` → `{"app_id":"Alacritty",…}` |
| niri-Keybinds mit Release-Event | **existiert nicht** | niri kennt nur `repeat`, `cooldown-ms`, `allow-when-locked`, `allow-inhibiting`, `hotkey-overlay-title` — kein Key-Up |
| `/dev/uinput` beschreibbar als User | **ja, ohne Setup** | ACL `user:daniel:rw-` durch systemd-`uaccess` |
| `/dev/input/event*` lesbar als User | **nein** | `root:input 0660`, User nicht in Gruppe `input` |

Hintergrund zum Portal: niri stellt `org.gnome.Mutter.ScreenCast` und `DisplayConfig`
bereit, damit `xdg-desktop-portal-gnome` Screencast bedienen kann — aber weder
`org.gnome.Mutter.RemoteDesktop` noch `org.gnome.Shell`. Damit fehlt dem GNOME-Backend
für Eingabe-Injektion und Shortcut-Grabbing der Unterbau. Ein anderes Backend, das diese
Interfaces unter niri liefern würde, existiert nicht.

Nebenbefund für die Paketierung: das GlobalShortcuts-Portal weist seit
xdg-desktop-portal 1.21 jeden Aufrufer mit leerer App-ID ab (`NotAllowed: An app id is
required`). Unsandboxed-Apps bekommen ihre ID aus dem systemd-Scope-Namen
(`app-<desktop-id>-<pid>.scope`), der zu einer installierten `.desktop`-Datei passen
muss. Im Test schlug der Aufruf ohne passende `.desktop`-Datei fehl und war mit ihr
erfolgreich. Für vooox ist das nur relevant, falls das Portal später doch genutzt wird.

**Konsequenz:** Der Layer-Shell-Pfad ist voll nutzbar — Overlay, freie
Platzierung, kein Fokusklau. Der Portal-Pfad für Shortcut und Auto-Paste ist tot; beides
läuft anders: der Shortcut über einen niri-`bind`, der Auto-Paste über ein eigenes
uinput-Gerät.

## 2. Funktionale Anforderungen

### Aufnahme & Steuerung

**FR-1 — Globaler Shortcut.** Entschieden: **niri-Keybind + IPC.**
Ein `bind` in `~/.config/niri/config.kdl` ruft `vooox --toggle` auf. Der zweite Prozess
reicht den Befehl an die laufende Instanz weiter und beendet sich sofort. Kein Portal,
keine Gruppen, keine Kernel-Schnittstelle, keine Rechteänderung.

*Umsetzung:* GTK `Application` besitzt über die `application_id` (`de.vooox.app`)
bereits eine D-Bus-Single-Instance. Mit `ApplicationFlags::HANDLES_COMMAND_LINE` bzw.
einer registrierten `SimpleAction` landet `--toggle` ohne eigenen IPC-Kanal in der
laufenden Instanz. `src/shortcuts.rs` entfällt damit vollständig, ebenso die
`rdev`-Abhängigkeit und der 30-ms-Poll auf den Shortcut-Channel.

**FR-2 — Toggle-Modus.** Der erste Tastendruck startet die Aufnahme, der zweite beendet
sie und startet die Transkription. Einziger Bedienmodus.

**FR-3 — Push-to-Talk: entfällt.** niri liefert keine Key-Release-Events, und der
evdev-Weg wurde bewusst verworfen. Ersatzlos gestrichen werden: `push_to_talk_enabled`
und `push_to_talk_threshold_ms` aus der Config, die `hold_id`/`ptt_active`-Logik in
`main.rs`, `set_ptt_active` im Panel, der violette PTT-Zustand und die Config-Option
`auto_paste_ptt` (siehe FR-17). Bestehende Config-Dateien mit diesen Schlüsseln müssen
weiterhin ladbar bleiben — die Felder werden beim Einlesen ignoriert.

**FR-4 — Mikrofon-Auswahl.** Eingabegerät wird in den Settings aus der cpal-Geräteliste
gewählt und persistiert; Default `"pulse"` (PipeWire/PulseAudio-Sink, folgt der
System-Auswahl). Ein Pegeltest-Toggle zeigt den Live-Eingangspegel.

**FR-5 — Aufnahme-Format.** f32-Samples in der nativen Rate des Geräts, Downmix auf
Mono, WAV-Kodierung für den Sidecar. Keine Änderung gegenüber heute.

### Overlay / Panel

**FR-6 — Zwei Panel-Modi.** `window` (480×260, Statuszeile, Timer, Pegelbalken,
editierbarer Transkript-Textbereich, Toast-Zeile) und `icon` (150×40 Pill mit
pulsierendem Punkt, 14-Balken-Waveform, mm:ss-Timer). Umschaltbar über Tray-Menü und
Panel-Menü, persistiert in der Config.

**FR-7 — Panel-Platzierung.** Overlay als Layer-Surface auf Layer `overlay`, Anchor
fest auf unten mittig mit 48 px Abstand, auf dem Monitor mit Tastaturfokus. Umgesetzt mit `gtk4-layer-shell` 0.8.1 auf der bestehenden
GTK4-Widget-Struktur — die Widgets selbst bleiben unverändert, nur der Fenstertyp
ändert sich.
**Entfällt:** Positionierung neben dem Mauszeiger und das
Merken der Position pro Monitor (`window_state.json`). Wayland kennt weder eine
globale Cursor-Abfrage noch clientseitiges Fensterpositionieren.

**FR-8 — Kein Fokusklau.** Layer-Surface mit `keyboard-interactivity = none` im
Aufnahme- und Verarbeitungszustand. Die App nimmt dem Zielfenster nie den Fokus, damit
die bisherige Rückgabe-Choreografie (`active_window_id` → `focus_window` →
`raise_window`) ersatzlos entfällt. Für den Window-Modus mit editierbarem Transkript
wird `on-demand` gesetzt, sobald der User ins Textfeld klickt.

**FR-9 — Zustandsanzeige.** Drei sichtbar unterscheidbare Zustände mit den heutigen
Farben: Aufnahme (rot, pulsierend), Verarbeitung (orange, wandernde Sinuswelle),
fertig (grün, Sweep-Animation, danach Ausblenden). Der violette PTT-Zustand entfällt.
Die Verarbeitungsanimation ist mindestens 600 ms sichtbar, auch wenn Whisper schneller ist.

### Transkription

**FR-10 — Sidecar-Lifecycle.** Python-Sidecar wird beim Start als Subprozess gespawnt,
meldet seinen Port über `VOOOX_PORT=XXXX` auf stdout, wird beim App-Shutdown per SIGTERM
beendet. Unverändert.

**FR-11 — Live-Vorschau.** Während der Aufnahme wird alle 200 ms geprüft, ob mindestens
3 Sekunden neues Audio vorliegen; falls ja, wird der bisherige Puffer transkribiert und
als Vorschau ins Panel geschrieben. Höchstens eine Anfrage gleichzeitig in Flight.

**FR-12 — Finale Transkription.** Nach Aufnahmeende wird das vollständige WAV gesendet;
Segmente werden im 50-ms-Takt gepollt und inkrementell ins Panel gestreamt.

**FR-13 — Modellverwaltung.** Sechs Modelle (`tiny`, `base`, `small`, `medium`,
`large-v2`, `large-v3`) mit Größen- und Downloaddauer-Anzeige; explizites Herunterladen
und Löschen aus dem HF-Cache (`~/.cache/huggingface/hub/models--Systran--faster-whisper-*`).
Nie impliziter Download beim Transkribieren (`local_files_only`).

**FR-14 — Sprache.** Auswahl der Transkriptionssprache in den Settings, persistiert,
beim Start an den Sidecar gepusht.

**FR-15 — GPU-Pfad.** NVIDIA-Erkennung über `lspci` + `nvidia-smi` (Treiber ≥ 525 für
CUDA 12), Installation von `nvidia-cublas-cu12` und `nvidia-cudnn-cu12` in die vooox-eigene
venv, Verifikation über `ctranslate2.get_cuda_device_count()`, plus manueller
Force-CPU-Schalter. Vollständig plattformneutral, unverändert übernehmen.

### Ausgabe

**FR-16 — Zwischenablage.** Das fertige Transkript landet immer in der Zwischenablage —
über `wl-copy` (`wlr-data-control`), **nicht** über das GTK-Clipboard. Gemessen: ein
Wayland-Client darf die Selection nur mit einem Serial aus einem Eingabe-Event setzen,
also praktisch nur mit Fokus. Das Overlay nimmt nach FR-8 nie Fokus, GTKs `set_text`
verpufft dort still. `wlr-data-control` kennt diese Einschränkung nicht. Fehlt
`wl-clipboard`, wird auf das GTK-Clipboard zurückgefallen (funktioniert dann nur, wenn
die App gerade zufällig Fokus hat) und die Einschränkung geloggt.

**FR-17 — Auto-Paste.** Optional, ein einzelner Schalter (`auto_paste`); die bisherige
Trennung nach Toggle- und PTT-Modus entfällt mit FR-3. Simuliert einen Einfüge-Tastendruck im zuvor fokussierten Fenster.
*Umsetzung:* eigenes virtuelles Keyboard über `/dev/uinput` (`evdev`-Crate,
`VirtualDevice`). Auf dem Zielsystem ist `/dev/uinput` per systemd-`uaccess`-ACL bereits
für den angemeldeten User beschreibbar — **keine Root-Rechte, keine Gruppe, kein
externer Daemon, kein `ydotool`**. Fällt der Zugriff aus (ACL fehlt, App läuft ohne
Session), degradiert die Funktion auf reines Kopieren in die Zwischenablage mit
sichtbarem Hinweis.
**Terminal-Erkennung bleibt erhalten** — anders als zunächst angenommen. `niri msg -j
focused-window` liefert die `app_id` des fokussierten Fensters; da das Panel als
Layer-Surface den Fokus nie nimmt (FR-8), ist das genau das Zielfenster. Die bestehende
`is_terminal_class`-Liste wird also weiterverwendet, gespeist aus der niri-IPC statt aus
`xprop`: Terminals bekommen `Ctrl+Shift+V`, alles andere `Ctrl+V`. Antwortet die IPC
nicht, wird auf `Ctrl+V` zurückgefallen.

**FR-18 — Clipboard-Erhalt.** Vor dem Auto-Paste wird der bisherige Clipboard-Inhalt
gelesen (`wl-paste`), das Transkript gesetzt, und nach dem Einfügen der alte Inhalt
wiederhergestellt. Nur Text kann so erhalten werden; alles andere wird danach geleert.
Zwischen Setzen und Tastendruck liegen 150 ms: der Compositor muss die
Selection-Ownership erst übergeben, sonst fragt das Zielfenster noch den alten Besitzer
und fügt den vorherigen Inhalt ein.

**FR-19 — History.** Die letzten 50 Transkripte mit Zeitstempel, Modell und Sprache in
`~/.local/share/vooox/history.jsonl`; eigenes Fenster zum Ansehen und Kopieren.

### Umgebung

**FR-20 — Tray-Icon.** StatusNotifierItem via ksni mit Menü: Einstellungen,
Diktierfenster, Verlauf, Modus-Umschaltung, Beenden. Icon wechselt bei Aufnahme.
Unverändert; auf GNOME weiterhin AppIndicator-Extension nötig.

**FR-21 — Setup-Wizard.** Beim ersten Start: Systemprüfung, venv-Installation,
GPU-Angebot, initiale Modellauswahl. Anzupassen sind die geprüften Voraussetzungen:
`xdotool`/`xprop` entfallen. Neu geprüft und angezeigt werden:
Schreibrecht auf `/dev/uinput` (für Auto-Paste) und ein Angebot, den passenden
`bind`-Block für `~/.config/niri/config.kdl` in die Zwischenablage zu legen.

**FR-22 — Autostart.** Schreibt bzw. entfernt `~/.config/autostart/vooox.desktop`,
mit `$APPIMAGE`-Pfad wenn als AppImage ausgeführt, sonst mit dem Pfad des laufenden
Binaries. Bei Paketinstallation ist das `/usr/bin/vooox` und damit versionsstabil.
Setzt eine aktive `xdg-desktop-autostart.target` voraus (unter niri gegeben);
alternativ `spawn-at-startup "vooox"` in der Compositor-Konfiguration.

**FR-23 — Headless-Testpfad.** `--test-pipeline <file.wav>` transkribiert ohne GUI und
gibt Segmente auf stdout aus. Muss ohne jede Wayland- oder Portal-Abhängigkeit laufen
(CI-tauglich).

---

## 3. Nicht-funktionale Anforderungen

**NFR-1 — Latenz.** Vom Loslassen der Taste bis zum ersten sichtbaren Segment
≤ 1,5 s bei Modell `small` auf GPU. Der Portal-Round-Trip für den Shortcut darf
höchstens 50 ms zur heutigen rdev-Latenz addieren.

**NFR-2 — Idle-Verbrauch.** Ohne Aufnahme keine laufenden Timer außer dem 30-ms-Event-
Poll; CPU-Last im Leerlauf < 1 %. Das geladene Whisper-Modell bleibt im Sidecar-RAM
(Trade-off zugunsten der Latenz, bewusst so).

**NFR-3 — Datenschutz.** Keine Netzwerkverbindung außer zu `127.0.0.1` und — nur bei
explizitem Modell-Download — zu HuggingFace. Kein Telemetrie-Kanal. Audio verlässt den
Rechner nie. Die App liest keine Tastatureingaben mit — der Shortcut kommt als
Prozessaufruf vom Compositor, nicht aus einem Eingabe-Stream.

**NFR-4 — Robustheit.** Fehlende optionale Komponenten (uinput-Zugriff, Tray-Host, GPU)
degradieren die App, statt sie zu blockieren. Jede Degradierung ist im
Setup-Wizard oder in den Settings sichtbar benannt, nicht nur auf stderr.

**NFR-5 — Kein Root zur Laufzeit.** Die App läuft als normaler User und startet keinen
Hilfsdaemon. Auto-Paste braucht dank uaccess-ACL keine Rechteänderung, der Shortcut
ebenfalls nicht. Es bleibt kein Setup-Schritt mit erhöhten Rechten übrig.

**NFR-6 — Startzeit.** Tray und Panel sind < 1 s nach Prozessstart bedienbar; das
Laden des Whisper-Modells läuft asynchron im Sidecar und blockiert die UI nicht.

**NFR-7 — Testbarkeit.** Reine Logik (Shortcut-Parsing, WAV-Kodierung, Mono-Downmix,
Config-Roundtrip, History-Rotation, Modell-Metadaten) bleibt frei von Wayland- und
GTK-Abhängigkeiten und in `cargo test --bin vooox` abgedeckt. Aktueller Stand:
24 Rust- + 7 Python-Tests. Die entfallenden xdotool-Parser-Tests (5) werden nicht
ersetzt, weil der Code entfällt.

**NFR-8 — Paketierung.** Auf Arch ist `packaging/arch/PKGBUILD` der primäre Weg
(`makepkg -si` → `/usr/bin/vooox`, Sidecar nach `/usr/share/vooox/whisper_server/`);
AppImage bleibt als distributionsunabhängige Alternative bestehen. GTK4 und Python
kommen in beiden Fällen vom System, die venv wird beim ersten Start im
User-Verzeichnis angelegt. Der Installationspfad muss über Versionen stabil sein, damit
Compositor-Keybind und Autostart ein Upgrade unbeschadet überstehen.
Neue Laufzeitabhängigkeiten: `gtk4-layer-shell` und `wl-clipboard` (beide auf CachyOS im
Repo). Keine Portal-Abhängigkeit, kein `ydotool`, kein `xdotool`.

**NFR-9 — Sprache der Oberfläche.** Deutsch, wie bisher.

**NFR-10 — Skalierung.** Fraktionales Scaling muss korrekt aussehen. Die heutige
Physical-Pixel-Rechnerei (`monitor_geometry_physical`, `scale_factor`) entfällt
ersatzlos — unter Layer-Shell wird in logischen Pixeln mit Anchors und Margins
gearbeitet.

---

## 4. Was gegenüber der X11-Version verloren geht

Bewusst zu akzeptieren, keine offenen Aufgaben:

1. Panel erscheint nicht mehr neben dem Mauszeiger, sondern an einem festen Anchor.
2. Panel-Position pro Monitor wird nicht mehr gemerkt.
3. Kein explizites Zurückgeben des Fokus an das vorherige Fenster. Unter Layer-Shell
   nicht nötig, weil der Fokus nie genommen wird.
4. Push-to-Talk entfällt komplett. Nur noch Toggle.
5. Der Shortcut wird in `~/.config/niri/config.kdl` gebunden, nicht in den
   vooox-Settings. Der Shortcut-Tab wird zu einem Hinweis mit kopierbarem Config-Block.

## 5. Abnahmekriterien

- `vooox --toggle` startet und stoppt die Aufnahme zuverlässig, während eine andere
  Anwendung im Vollbild Fokus hat.
- Ein zweiter `vooox`-Start ohne laufende Instanz startet die App normal, statt ins
  Leere zu laufen.
- Auto-Paste landet im zuvor fokussierten Fenster, nicht im vooox-Panel.
- Nach dem Auto-Paste enthält die Zwischenablage wieder den vorherigen Inhalt.
- Panel überlagert Vollbild-Anwendungen sichtbar und nimmt ihnen nicht den Fokus.
- Fraktionales Scaling (125 %, 150 %) zeigt kein verzerrtes oder falsch platziertes Panel.
- Ohne Schreibrecht auf `/dev/uinput` startet die App, zeigt die Einschränkung an und
  kopiert weiterhin in die Zwischenablage.
- `--test-pipeline` läuft in einer Umgebung ohne Wayland-Display durch.
- `cargo test --bin vooox` und die Python-Sidecar-Tests sind grün.

---

## 6. Entschieden bzw. noch offen

Entschieden:

- Compositor: niri. Layer-Shell-Pfad, keine Fallback-Variante für GNOME/KDE.
- Shortcut: niri-`bind` auf `vooox --toggle` über die GTK-Single-Instance. Kein Portal,
  kein evdev, keine Gruppe `input`.
- Push-to-Talk: gestrichen.
- Auto-Paste: eigenes uinput-Device, kein `ydotool`, kein Portal.
- Einfügekürzel: weiter pro Zielanwendung, `app_id` kommt aus der niri-IPC.

- Panel-Anchor: unten mittig, 48 px Abstand, fest verdrahtet — nicht konfigurierbar.
- Auslieferung: Arch-Paket über `packaging/arch/PKGBUILD`, Installationspfad
  `/usr/bin/vooox`.

Keine offenen Punkte mehr.

## 7. Umsetzungsstand

Portiert und auf dem Zielsystem verifiziert: Shortcut über niri-`bind`, Layer-Shell-
Overlay ohne Fokusklau, Auto-Paste über uinput, Zwischenablage über `wlr-data-control`,
Zielerkennung über die niri-IPC, Paketierung für Arch.

Beim Testen gefunden und mitbehoben — alle drei vorbestehend, keine Folge des Ports:

1. Der WebSocket-Client behandelte jeden Nicht-Text-Frame als Protokollfehler; die
   Keepalive-Pings während eines langen Modell-Downloads brachen diesen damit ab.
2. Der Sidecar überlebte ein hartes Beenden der App und hielt mehrere GB VRAM fest —
   der nächste Start scheiterte dann an CUDA-OOM. Jetzt `PR_SET_PDEATHSIG`.
3. CTranslate2 fand `libcublas.so.12` nicht, weil die pip-Wheels sie außerhalb des
   Linker-Suchpfads ablegen. `server.py` lädt sie jetzt vor dem Import vor.

Offen, bewusst nicht angefasst:

- Der Setup-Wizard prüft `/dev/uinput` und `niri`, aber noch nicht `wl-clipboard`.
- `gpu.rs` meldet die GPU als einsatzbereit, sobald `ctranslate2` ein CUDA-Device
  zählt. Genau diese Prüfung war grün, während `libcublas` nicht ladbar war — ein
  echter Mini-Inferenzlauf wäre das belastbarere Signal.
- Die Python-Sidecar-Tests liefen nicht: `pytest` ist weder im System noch in der venv
  installiert.
