# Project Instructions (Single Source of Truth)

This directory (`.claude/`) is the canonical source of project rules, skills, and agent settings.
All other agent entrypoints (`CLAUDE.md`, `GEMINI.md`, `AGENTS.md`, `.agent/`, `.agents/`) refer here.

## Project Overview

A lightweight native **Desktop Cat Companion** starring **Maru** (a chonky grey-brown mackerel tabby modeled from reference photos), built with a **Pure Rust Core** (`tiny-skia` 2D vector renderer, second-order spring physics, procedural 48 kHz audio DSP, 2.5D head tracking, 4-limb NKRO keyboard/mouse/scroll mirroring).

- **Current priority**: Windows 10/11 (`x86_64-pc-windows-msvc`) — 100% Rust (`windows` crate + on-demand `egui` Settings & Live Recolor Studio).
- **Future target (Phase 6)**: macOS Apple Silicon (`aarch64-apple-darwin`) — thin Swift + SwiftUI shell calling the shared Rust Core via `cat-ffi` (`.a` staticlib + C header).
- **Out of scope**: Linux, Intel macOS, multi-skin `.kurocat` / Dressing Room / `SkinSwap` / `PartTextureWarp` / MCP server.

## Mandatory Reading

Before planning or modifying code, read:

- Full architecture & implementation spec: `docs/DESIGN.md`
- Strict Git & attribution rules: `.claude/rules/git-hygiene.md`
- Core architecture boundaries: `.claude/rules/architecture.md`
- Non-negotiable engineering invariants: `.claude/rules/red-lines.md`

## Key Rules Summary

1. **Zero AI/Agent Attribution & Conventional Commits** — Follow Conventional Commits (`feat`, `fix`, `docs`, `chore`, etc.) and NEVER add `Co-authored-by`, copyright notices, or generator footers naming Claude, Codex, Gemini, Antigravity, Copilot, or any AI agent anywhere in commit messages, PR descriptions, docs, or code. See `.claude/rules/git-hygiene.md`.
2. **Keep Core OS-Free** — `cat-rig`, `cat-character`, `cat-input-state`, `cat-physics`, `cat-renderer`, and `cat-audio` must remain 100% platform-independent so Windows and macOS Apple Silicon share identical behavior and pixel output.
3. **Respect the 10 Red-Lines** — Never violate forearm visual consistency, in-place drag + headphone retention, static keyboard caching, 10 ms Win32 message-drain cap, `WM_DPICHANGED` drag safety, separate non-layered OBS Green Screen HWND, non-QWERTY `HKL` handling, silent stuck-key reset, password privacy suppression, or idle audio device release.
4. **Format & Verify Before Finishing** — Run `npm run format:check` (Prettier for Markdown/JSON/YAML), `cargo fmt --all -- --check`, `cargo test`, and `cargo clippy --workspace --all-targets` whenever applicable.
