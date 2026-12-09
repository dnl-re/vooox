---
id: TASK-19
title: Add local CrispASR and quick model switching
status: Done
assignee:
  - Codex
created_date: '2026-12-09 11:55'
updated_date: '2026-12-09 12:09'
labels: []
dependencies: []
references:
  - 'https://github.com/CrispStrobe/CrispASR/blob/v0.8.57/docs/server.md'
ordinal: 13500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Support local Cohere Transcribe 2 and Nano in Vooox alongside the existing Whisper flow. Make changing installed models straightforward for desktop dictation.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CrispASR handles completed dictations with either Cohere model.
- [x] #2 Users can switch installed models while Vooox is idle and see which one is active.
- [x] #3 Existing Whisper configurations and preview continue to work.
- [x] #4 Local setup and a headless smoke test are documented.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Add a shared transcription result interface and local CrispASR HTTP client/process support.
2. Route desktop dictation and headless pipeline through the selected backend. Keep Whisper previews, reserve model changes for idle, and restore the old selection on failure.
3. Add a tray model menu, keep Whisper setup and downloads available, and document local setup.
4. Exercise protocol and pipeline regressions, and commit focused increments.

Restart CrispASR on model changes because upstream hot reload briefly holds both models in memory. Give CrispASR an application-managed temporary audio directory.

Verify real dictation with an isolated virtual microphone, tray selection and rollback, and the large model on the laptop GPU.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Both Cohere GGUF variants and Whisper small transcribed the German WAV fixture via the actual Vooox executable. The large Cohere model also ran on CUDA0 on the RTX 4060 Laptop GPU.

The tray D-Bus smoke test exercised Whisper → Nano → Transcribe 2 → Whisper, checked persistence and recovered from an invalid GGUF. The virtual-microphone test found an upstream scratch-path failure with a read-only cache, addressed with a private temporary directory.

The final build transcribed the fixture via an isolated virtual microphone with Whisper, Transcribe 2 Nano, and Transcribe 2. Verified a Whisper preview request before stopping and actual tray state/persistence, including rollback on a corrupt GGUF. The final CUDA smoke test confirmed CUDA0 on the RTX 4060 Laptop GPU.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Vooox now selects Whisper or CrispASR models from the tray, dictation panel, and settings. The ASR worker owns one local sidecar and restores the previous model after a failed switch. A private scratch directory keeps CrispASR audio uploads writable even in a restricted environment. The README documents manual model setup and the headless test. Verified with 26 Rust tests, 7 sidecar tests, the isolated live dictation and tray test, and a real CUDA run of the large Q8_0 model. Physical microphone, compositor hotkey and auto-paste still need a user check.
<!-- SECTION:FINAL_SUMMARY:END -->
