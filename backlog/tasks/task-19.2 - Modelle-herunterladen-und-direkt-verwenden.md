---
id: TASK-19.2
title: Modelle herunterladen und direkt verwenden
status: In Progress
assignee:
  - codex
created_date: '2026-12-10 09:56'
updated_date: '2026-12-10 09:59'
labels: []
dependencies: []
parent_task_id: TASK-19
type: enhancement
ordinal: 16500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Fehlende Modelle und die getestete CrispASR CUDA-Laufzeit aus der App heraus dauerhaft einrichten und danach aktivieren. Keine Migration oder beliebige Modellimporte.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Die Einstellungen bieten eine einzige Aktion zum Herunterladen und Verwenden beziehungsweise Verwenden vorhandener Modelle.
- [ ] #2 Fehlende Cohere-Modelle und CrispASR werden geprüft und dauerhaft installiert; Fortschritt und Fehler sind sichtbar.
- [ ] #3 Ein fehlgeschlagener Wechsel erhält das bisherige Modell; vorhandene Modelle sind löschbar, das aktive Modell bleibt geschützt.
- [ ] #4 Das Tray bietet vorhandene Modelle zum Wechseln und führt bei fehlenden Modellen zu den Einstellungen.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Verifizierte Release- und Modell-Metadaten beziehen; Streamingdownloads mit Fortschritt, SHA-256 und atomarer Ablage sowie sicherer Archivextraktion implementieren.
2. CrispASR-Laufzeit dauerhaft auflösen und vorhandenen Worker zur Aktivierung und Wiederherstellung nutzen.
3. Einstellungen auf eine Aktion mit Fortschritt und Löschen umbauen; Tray bei fehlenden Modellen zu Einstellungen führen.
4. Unit- und Integrationsprüfungen einschließlich Fehlerfall, Modellwechsel und realer isolierter Erstinstallation durchführen; dokumentieren und committen.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
CrispASR CUDA13 v0.8.57 und Nano GGUF wurden in einem isolierten Verzeichnis heruntergeladen, SHA-256-geprüft und mit echter Transkription (CPU) erfolgreich getestet. 28 Unit-Tests bestehen. Manueller UI-Test und Auto-Paste unter Niri stehen noch aus; Paket erst nach Bestätigung bauen.
<!-- SECTION:NOTES:END -->
