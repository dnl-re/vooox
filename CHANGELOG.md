# Changelog

## 0.3.1 – 2026-12-16

### Geändert

- Die Installation von Whisper- und CUDA-Abhängigkeiten verwendet festgelegte Versionen und prüft die SHA-256-Hashes der heruntergeladenen Wheels.

### Behoben

- Eine Wiederherstellung ohne erkannten Text öffnet beim Start keine Meldung mehr; die Audiosicherung bleibt erhalten.
- Python-Abhängigkeiten mit bekannten Sicherheitsmeldungen wurden aktualisiert.
- Rust-Abhängigkeiten mit bekannten Sicherheitsmeldungen wurden aktualisiert.

## Noch nicht veröffentlicht

## 0.3.0 – 2026-12-11

### Hinzugefügt

- Der Aufnahmepunkt im Overlay pausiert die Aufnahme per Mausklick und setzt sie wieder fort.
- Aufnahmen werden während des Diktats lokal gesichert und können nach einem Neustart als Text als Vorschau angezeigt, kopiert oder verworfen werden.
- Nach einem Diktat zeigen Overlay und Verlauf die Wartezeit bis zur Übergabe an. Neue Verlaufseinträge speichern außerdem Aufnahmedauer und Verarbeitungszeiten.

### Geändert

- Wiederhergestellte Diktate erscheinen direkt als begrenzte Vorschau im Dialog und können vollständig in die Zwischenablage kopiert werden.
- Auto-Paste sendet das Einfügekürzel direkt nach dem Kopieren, ohne die Abschlussanimation abzuwarten.

## 0.2.0 – 2026-12-10

Erstes dokumentiertes Release von Vooox.

### Hinzugefügt

- Cohere Transcribe 2 und Transcribe 2 Nano mit lokaler Transkription über CrispASR.
- Modelle und die benötigte CrispASR-CUDA-Laufzeit in den Einstellungen herunterladen und aktivieren.
- Transkriptionsvorschau während der Aufnahme für Whisper und CrispASR.
- Modellwechsel über das Tray und die Einstellungen.

### Geändert

- Das kompakte Aufnahme-Icon ersetzt das bisherige Diktierfenster.
- Die Transkriptionsvorschau kann in den Einstellungen abgeschaltet werden.
- Fehlende Modelle sind im Tray gekennzeichnet und führen zur Modellverwaltung.

### Behoben

- Die Verbindung zu CrispASR bleibt nach längeren Pausen nutzbar.
- Das aktive Modell ist in der Modellverwaltung als aktiv gekennzeichnet.
