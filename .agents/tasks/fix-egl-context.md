# Task: Fix EGL Context & FemtoVG Initialization

## Status: DONE

### Checklist
- [x] Create `.agents/tasks/fix-egl-context.md`
- [x] Fix EGL context initialization in `crates/shlo-platform/src/renderer/egl_context.rs`:
  - [x] Call `egl.bind_api(egl::OPENGL_ES_API)` before selecting config and creating context
  - [x] Immediately after `egl.create_window_surface(...)`, call `egl.make_current(...)` so the GL context is active before Slint/FemtoVG queries `GL_VERSION`
  - [x] Add explicit `make_current(&self) -> Result<()>` helper and robust error conversion
- [x] Fix Wayland handshake in `crates/shlo-platform/src/runtime.rs`:
  - [x] Add initial handshake dispatch loop (up to 20 iterations with small timeout) waiting for `state.configured`
  - [x] Ensure valid non-zero dimensions are passed to `WaylandEglContext` and `LayerShellFemtoVGWindow`
- [x] Verification:
  - [x] Run `cargo check --workspace` in Nix dev shell (0 errors, 0 warnings)
  - [x] Run `cargo test --workspace` in Nix dev shell (all 5 test suites passed)
  - [x] Track git changes without committing
  - [x] Report resolution back to caller agent
