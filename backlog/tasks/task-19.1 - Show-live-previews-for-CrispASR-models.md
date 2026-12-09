---
id: TASK-19.1
title: Show live previews for CrispASR models
status: Done
assignee:
  - Codex
created_date: '2026-12-09 17:27'
updated_date: '2026-12-09 17:32'
labels: []
dependencies: []
parent_task_id: TASK-19
ordinal: 14500
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extend the existing recording preview to local CrispASR Cohere models in both icon and dictation window modes, preserving the complete final transcription.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CrispASR shows updated transcription during recording.
- [x] #2 The final result remains complete after stopping, including when a preview is in progress.
- [x] #3 Whisper preview remains functional.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Enable the existing periodic full-audio preview for CrispASR and keep the serialized final request after any in-flight preview. Update the user-facing description. Validate with a simulated local ASR server and virtual microphone, including stopping while preview is running, plus Rust tests.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
CrispASR Nano CPU preview reached the actual GTK preview handler during an isolated microphone recording. Stopping while a second preview request was in flight produced a final transcript containing all three clips. Whisper Small preview also reached the handler. All 26 Rust tests passed. Real GPU and physical microphone were not tested.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Enabled the existing periodic transcription preview for the CrispASR backend. The final transcription remains queued behind an in-flight preview and covers the complete recording. Updated README. Verified using a local CrispASR Nano server and virtual microphone, a Whisper preview, and all Rust tests.
<!-- SECTION:FINAL_SUMMARY:END -->
