# Changelog

All notable changes to this project are documented here. Format based on Keep a Changelog; versions follow SemVer.

## [Unreleased]

### Added
- Stage 2 (foundation): Cargo workspace with `nova-security` (navigation/URL policy, `Secret<T>`), `nova-storage`
  (SQLite WAL, versioned migrations), `nova-data` (typed settings with merge-patch and recovery, profiles) and
  `nova-engine` (own WebView2 controllers in one shared environment, profiles, navigation events). Tauri app with
  14 capability-restricted IPC commands, structured `AppError`, rolling logs, ts-rs bindings, a Svelte test shell,
  `scripts/check.ps1` and a debug `--selftest` (13/13). See `docs/TESTING.md`.
- Stage 1: throwaway proof of concept in `poc/` (Tauri 2 multiwebview + direct WebView2 COM): tabs, navigation, profiles, IPC isolation, TrySuspend, request interception, MV3 extensions, CRX3 store download/verification, memory/CPU sampling, automated self-test (27/27 + 12/12 pass). Report: `docs/POC-REPORT.md`.
- Stage 0: architecture, decision log, security model, roadmap and testing strategy (`docs/`). No code yet.
