# Changelog

## Noch nicht veröffentlicht

### Hinzugefügt

- Nach einem Diktat zeigen Overlay und Verlauf die Wartezeit bis zur Übergabe an. Neue Verlaufseinträge speichern außerdem Aufnahmedauer und Verarbeitungszeiten.

### Geändert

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
