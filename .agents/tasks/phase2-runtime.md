# Task: Phase 2 - Full Runtime Implementation, Wayland Layer-Shell + FemtoVG / Input Dispatch & Service Wiring

## Status: DONE

### Checklist
- [x] Initialize `.agents/tasks/phase2-runtime.md` with detailed atomic steps
- [x] UI Refinement (`crates/shlo-ui`):
  - [x] Polish `theme.slint` with Noctalia-inspired palette (catppuccin/tokyo-night tones, glassmorphism translucent borders, subtle elevation)
  - [x] Refine `main_bar.slint` with elegant pill modules, active/empty/occupied workspace indicators, icons, clock, and battery/CPU/memory pills
  - [x] Update `shlo-ui` adapters and test suite
- [x] Wayland Layer-Shell & Pointer Dispatch (`crates/shlo-platform`):
  - [x] Add `PointerHandler` delegate and implementation in `shlo-platform`
  - [x] Pointer motion, enter, leave, button press, and button release dispatching to Slint `Window`
  - [x] Support scale factor and resize handling
- [x] Slint FemtoVG / EGL Custom Platform (`crates/shlo-platform`):
  - [x] Implement EGL display, context, and surface lifecycle with `wayland-egl` and `khronos-egl` (`WaylandEglContext` implementing `OpenGLInterface`)
  - [x] Connect FemtoVG OpenGL renderer (`FemtoVGOpenGLRenderer`) to render Slint components onto Wayland EGL surface (`LayerShellFemtoVGWindow`)
  - [x] Implement `slint::platform::WindowAdapter` and `slint::platform::Platform` (`ShloPlatform`)
  - [x] Provide event loop integration with Calloop (`LayerShellRuntime`)
- [x] Background Services & Event Wiring (`crates/shlo-services` & `apps/shlo`):
  - [x] Connect Hyprland initial query (`workspaces`, `activewindow`) to populate bar immediately on launch
  - [x] Stream Hyprland events to Slint UI via `slint::invoke_from_event_loop`
  - [x] Wire periodic telemetry tickers (clock, battery, CPU, memory) to Slint UI properties
  - [x] Connect UI callbacks: `workspace_clicked(id)` -> `hyprland.switch_workspace(id)`, `launcher_clicked()`
- [x] Verification & Testing:
  - [x] Run `cargo check --workspace` inside Nix dev shell (0 errors, 0 warnings)
  - [x] Run `cargo test --workspace` inside Nix dev shell (all unit test suites green)
  - [x] Run `just check-fast` and `just docs-check`
  - [x] Stage git changes without committing
  - [x] Report progress and results back to caller agent
