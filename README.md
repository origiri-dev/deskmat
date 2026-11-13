<!-- Generated from tmtroot/readme.tmt. Edit that, then `tomet export .`. -->

# shlo

Modern, elegant Wayland desktop shell designed for Hyprland on NixOS, built with Slint and FemtoVG.

## Overview

`shlo` provides a lightweight, GPU-accelerated desktop shell featuring status bars, launchers, notifications, and media controls integrated natively with Hyprland IPC and Wayland Layer Shell.

## Architecture & Workspace Layout

- `apps/shlo` (`shlo`) -- Main desktop shell executable and daemon.
- `crates/shlo-core` (`shlo-core`) -- Core domain types, system configuration, and event bus definitions.
- `crates/shlo-platform` (`shlo-platform`) -- Wayland layer-shell integration, event loop (calloop), and Slint custom platform with FemtoVG renderer.
- `crates/shlo-services` (`shlo-services`) -- Async services for Hyprland IPC, system telemetry, MPRIS2, and notifications.
- `crates/shlo-ui` (`shlo-ui`) -- Slint UI components, themes, and presentation models.

## Building and Running

### Prerequisites

- Rust stable (2024 edition)
- Wayland and graphics libraries (`libwayland`, `libxkbcommon`, `fontconfig`, `libGL`, `mesa`)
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
cargo run -p shlo
```

### Run Tests

```bash
just test-fast
```

