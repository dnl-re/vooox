---
id: TASK-20.1
title: GitHub-Releases automatisiert bauen
status: In Progress
assignee:
  - codex
created_date: '2026-12-10 11:19'
updated_date: '2026-12-10 11:34'
labels: []
dependencies: []
parent_task_id: TASK-20
type: enhancement
ordinal: 18500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Versionstags sollen ein Arch-Paket inklusive Tests bauen und einen GitHub Release mit Prüfsumme und Changelog veröffentlichen.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ein Versionstag löst einen geprüften Arch-Paketbau und die Veröffentlichung mit SHA-256 und passenden Release-Notizen aus.
- [x] #2 Unpassende Versionen und fehlende Release-Notizen verhindern die Veröffentlichung.
- [x] #3 Der Ablauf ist dokumentiert und wird ohne Veröffentlichung eines echten Testreleases überprüft.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Release-Workflow für Versionstag und manuelle nicht veröffentlichende Prüfung erstellen, inklusive Tag-/Cargo-/Changelog-Abgleich.
2. Paket und Tests in Arch-Linux-Container als normaler Benutzer ausführen; SHA-256 und Release-Notizen erzeugen.
3. Nur Tag-Push veröffentlicht ein neues Release; erneute Ausführung darf bestehende Releases nicht ersetzen.
4. Workflow und Versionsprüfung lokal prüfen, Commit pushen und Workflow über manuelle Prüfung auf GitHub ausführen; Ergebnis prüfen.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
GitHub-Probelauf 48535672173 für Tag v0.2.0 mit Workflow-Commit 3c60865 erfolgreich: Arch-Paket und Tests gebaut, Artefakt heruntergeladen, Paketversion und SHA-256 geprüft; Veröffentlichung wie vorgesehen übersprungen. actionlint und lokale Negativtests für ungültige Tags, abweichende Cargo-Version und fehlende Changelog-Abschnitte bestanden. Der Veröffentlichungsschritt wird erst beim nächsten echten Release-Tag ausgeführt und ist noch nicht praktisch geprüft.
<!-- SECTION:NOTES:END -->
