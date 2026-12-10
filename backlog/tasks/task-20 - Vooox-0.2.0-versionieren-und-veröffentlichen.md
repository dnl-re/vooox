---
id: TASK-20
title: Vooox 0.2.0 versionieren und veröffentlichen
status: Done
assignee:
  - codex
created_date: '2026-12-10 11:16'
updated_date: '2026-12-10 11:18'
labels: []
dependencies: []
type: task
ordinal: 17500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Ab 0.2.0 nutzerorientiertes Changelog und dokumentierten Releaseablauf etablieren; Arch-Paket und Prüfsumme über GitHub Releases bereitstellen.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Changelog und Projektanweisungen dokumentieren die vereinbarte Versions- und Releasepraxis.
- [x] #2 Version 0.2.0 ist konsistent markiert; das Arch-Paket ist gebaut und geprüft.
- [x] #3 GitHub Release v0.2.0 enthält Release-Notizen, Paket und Prüfsumme.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. AGENTS.md mit vereinbarter Changelog- und Releasekonvention sowie README-Anleitung und CHANGELOG.md anlegen.
2. Cargo-Version und Lockfile auf 0.2.0 setzen; PKGBUILD für getaggte Releases und eindeutig versionierte Entwicklungsstände anpassen.
3. Release committen und taggen, Arch-Paket bauen und testen, SHA-256 erzeugen.
4. Remote-Stand prüfen, Branch und Tag pushen und GitHub Release mit Paket und Prüfsumme veröffentlichen.
<!-- SECTION:PLAN:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Version 0.2.0 mit Releasekonventionen, Changelog und Arch-Paket veröffentlicht. Das Paket wurde aus Tag v0.2.0 gebaut, 29 Tests bestehen, und der GitHub-Asset-Digest stimmt mit der lokalen SHA-256-Prüfsumme überein. Release: https://github.com/dnl-re/vooox/releases/tag/v0.2.0
<!-- SECTION:FINAL_SUMMARY:END -->
