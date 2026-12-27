<!-- Generated from tmtroot/readme.tmt. Edit that, then `tomet export .`. -->

# deskmat

Modern, elegant Wayland desktop shell designed for Hyprland on NixOS, built with Slint and its software renderer.

## Overview

`deskmat` provides a lightweight, software-rendered desktop shell featuring status bars, launchers, notifications, and media controls integrated natively with Hyprland IPC and Wayland Layer Shell.

## Architecture & Workspace Layout

- `apps/desktop` (`deskmat`) -- Main desktop shell executable and daemon.
- `apps/cli` (`deskmatctl`) -- Command-line client that controls the running shell over IPC.
- `apps/settings` (`deskmat-settings`) -- Standalone settings window.
- `crates/deskmat-core` (`deskmat-core`) -- Domain types, configuration, and the events services send.
- `crates/deskmat-ipc` (`deskmat-ipc`) -- Local Unix socket IPC protocol, server, and client.
- `crates/deskmat-platform` (`deskmat-platform`) -- Slint windows on Wayland layer-shell surfaces: event loop, software rendering at any scale, input, and input methods.
- `crates/deskmat-services` (`deskmat-services`) -- Services for applications, icons, Hyprland IPC, system telemetry, media players, and notifications.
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

