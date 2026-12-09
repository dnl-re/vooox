---
id: TASK-13.1
title: Diktierfenster durch Aufnahme-Overlay mit optionaler Vorschau ersetzen
status: In Progress
assignee:
  - codex
created_date: '2026-12-09 17:39'
updated_date: '2026-12-09 17:42'
labels: []
dependencies: []
parent_task_id: TASK-13
type: enhancement
ordinal: 15500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Das kompakte Aufnahme-Overlay ist die einzige Diktieroberfläche. Die Vorschau für Whisper und CrispASR ist standardmäßig aktiv und in den Einstellungen abschaltbar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Diktierfenster und Moduswahl entfallen; alte Konfigurationen behalten ihr Modell und verwenden das kompakte Overlay.
- [x] #2 Die Vorschau ist standardmäßig aktiv und ihre Einstellung bleibt nach Neustart erhalten. Bei ausgeschalteter Vorschau startet nur die finale Transkription.
- [ ] #3 Die vollständige Transkription wird weiterhin für Verlauf und Zwischenablage bzw. Auto-Paste verwendet.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Entferne Fensterlayout, Modus-Konfiguration, Menüs und Actions. Belasse Modellwechsel in Tray und Einstellungen, öffne Einstellungen bei erneutem regulärem Start.
2. Entferne Segment-Ausgaben aus dem UI-Worker und nutze den vollständigen Rückgabewert für Verlauf und Einfügen. Behalte Overlay und Animationen.
3. Ergänze einen rückwärtskompatiblen Preview-Schalter, der die Zwischenanfragen unterbindet.
4. Prüfe Konfigurationsmigration und führe Aufnahme mit/ohne Vorschau in isolierter Sitzung aus.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Code in 4355422. 27 Rust-Tests bestanden. Isolierter GTK-Test mit virtuellem Mikrofon und CrispASR Nano prüft alte Fensterkonfiguration, Tray, Vorschau, Speichern über die UI, Neustart und genau eine Anfrage bei deaktivierter Vorschau. Finaler Text stimmt in beiden Läufen mit dem Verlauf und den an wl-copy übergebenen Daten überein. Whisper Small im Headless-Test liefert vollständigen Text. Physisches Auto-Paste unter Niri bleibt für den manuellen Test offen.
<!-- SECTION:NOTES:END -->
