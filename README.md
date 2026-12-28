<!-- Generated from tmtroot/readme.tmt. Edit that, then `tomet export .`. -->

# deskmat

Modern, elegant Wayland desktop shell designed for Hyprland on NixOS, built with Slint and its software renderer.

## Overview

`deskmat` provides a lightweight, software-rendered desktop shell featuring status bars, launchers, notifications, and media controls integrated natively with Hyprland IPC and Wayland Layer Shell.

## Architecture & Workspace Layout

- `apps/desktop` (`deskmat`) -- Main desktop shell executable and daemon.
- `apps/cli` (`deskmatctl`) -- Command-line client that controls the running shell over IPC.
- `apps/lock` (`deskmat-lock`) -- Lock screen, a program of its own so that the session stays locked whatever happens to the shell.
- `apps/settings` (`deskmat-settings`) -- Standalone settings window.
- `crates/deskmat-core` (`deskmat-core`) -- Domain types, configuration, and the events services send.
- `crates/deskmat-ipc` (`deskmat-ipc`) -- Local Unix socket IPC protocol, server, and client.
- `crates/deskmat-platform` (`deskmat-platform`) -- Slint windows on Wayland layer-shell surfaces: event loop, software rendering at any scale, input, and input methods.
- `crates/deskmat-services` (`deskmat-services`) -- Services for applications, icons, Hyprland IPC, sound, monitor brightness, system telemetry, media players, the system tray, and notifications.
- `crates/deskmat-ui` (`deskmat-ui`) -- Slint UI components, themes, and presentation models.

## Building and Running

### Prerequisites

- Rust stable (2024 edition)
- Wayland and font libraries (`libwayland`, `libxkbcommon`, `fontconfig`) and `libpam`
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

### Run with Nix

```bash
nix run github:origiri-dev/deskmat
```

Builds of `main` for `x86_64-linux` are in the binary cache `origiri.cachix.org`, which the flake names. Nix asks once whether to trust it.

### Run with the Session (Home Manager)

```nix
imports = [ inputs.deskmat.homeManagerModules.default ];
programs.deskmat.enable = true;
```

This installs the shell. Start it from Hyprland, so that it does not open in other sessions:

```lua
hl.on("hyprland.start", function() hl.exec_cmd("deskmat") end)
```

Or have it run as the user service `deskmat` in every graphical session, and started again if it fails, with `programs.deskmat.systemd.enable = true;`.

### The Lock Screen

`deskmatctl lock` locks the session, and so does the machine before it sleeps. Whether your password unlocks it can be tried in a terminal, without locking anything:

```bash
deskmat-lock --check
```

Passwords are checked by PAM with the configuration `deskmat` if there is one (on NixOS, `security.pam.services.deskmat = { };`), else with `login`.

### Run Tests

```bash
just test-fast
```

