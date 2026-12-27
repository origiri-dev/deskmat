<!-- Generated from tmtroot/readme.tmt. Edit that, then `tomet export .`. -->

# deskmat

Modern, elegant Wayland desktop shell designed for Hyprland on NixOS, built with Slint and its software renderer.

## Overview

`deskmat` provides a lightweight, software-rendered desktop shell featuring status bars, launchers, notifications, and media controls integrated natively with Hyprland IPC and Wayland Layer Shell.

## Architecture & Workspace Layout

- `apps/desktop` (`deskmat`) -- Main desktop shell executable and daemon.
- `apps/cli` (`deskmatctl`) -- Command-line client that controls the running shell over IPC.
- `apps/settings` (`deskmat-settings`) -- Standalone settings window.
- `crates/deskmat-core` (`deskmat-core`) -- Core domain types, system configuration, and event bus definitions.
- `crates/deskmat-ipc` (`deskmat-ipc`) -- Local Unix socket IPC protocol, server, and client.
- `crates/deskmat-platform` (`deskmat-platform`) -- Wayland layer-shell integration, event loop (calloop), and Slint custom platform with software renderer.
- `crates/deskmat-services` (`deskmat-services`) -- Async services for Hyprland IPC, system telemetry, MPRIS2, and notifications.
- `crates/deskmat-ui` (`deskmat-ui`) -- Slint UI components, themes, and presentation models.

## Building and Running

### Prerequisites

- Rust stable (2024 edition)
- Wayland and font libraries (`libwayland`, `libxkbcommon`, `fontconfig`)
- Or enter the development shell using Nix:

```bash
nix develop
```

### Fast Type-Check

```bash
just check-fast
```

### Build and Run Shell

```bash
cargo run -p deskmat
```

### Run Tests

```bash
just test-fast
```

