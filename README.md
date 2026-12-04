# Maru Desktop

A lightweight, native 2.5D desktop cat companion starring **Maru**, built with a **Pure Rust Core** (`tiny-skia` procedural vector renderer, damped-spring physics, 48 kHz procedural mechanical switch & purr audio DSP, hardware-level NKRO keyboard/mouse/scroll mirroring).

## Platform Focus

- **Windows 10/11 (`x86_64-pc-windows-msvc`)** — Primary target, 100% Rust (`windows` crate + on-demand `egui` Settings & Live Recolor Studio).
- **macOS Apple Silicon (`aarch64-apple-darwin`)** — Planned Phase 6 thin Swift + SwiftUI shell calling the shared Rust Core via `cat-ffi`.

## Architecture & Spec

See [docs/DESIGN.md](docs/DESIGN.md) for the complete technical blueprint and implementation roadmap.

## Local Git Hooks & Formatting Setup

This repository enforces **Conventional Commits** and blocks AI/agent attribution via `.githooks/commit-msg`. Enable the hook on fresh clones with:

```sh
git config core.hooksPath .githooks
```

Format Markdown, JSON, and YAML files with Prettier:

```sh
npm install
npm run format
npm run format:check
```
