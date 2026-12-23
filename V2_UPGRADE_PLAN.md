# MW3rust v2.0.0 — Upgrade Plan & Technical Audit

## 1. Repository & Environment Audit
- **Repository root**: `/data/user/0/ai.antigem/files/home/projects/MW3rust`
- **Git remote**: `https://github.com/uknwme5/MW3rust.git` (branch `main`)
- **Baseline commit**: `05b0cc7` (`Initial release: MW3rust v1.0.0 pure-Rust 3D tactical FPS`)
- **Uncommitted changes at audit start**: None (clean working tree)
- **Toolchain**: `rustc 1.100.1`, `cargo 1.100.1` (ARM64 Android Termux host), `aapt2`, `apksigner`, `keytool`, `readelf`, `python3`, `gh`
- **Android SDK jar**: `~/.cache/android-sdk/platform-35/android-35/android.jar` (API 35)
- **Signing keystore**: `~/.android/mw3rust.keystore` (PKCS12, untracked)
- **Baseline build/test**: `cargo check --all-targets` passed; `cargo test --lib` passed `6/6` tests
- **Baseline APK**: `dist/MW3rust-v1.0.0.apk` (557,587 bytes, ~0.53 MB)
- **Available disk**: ~13 GB free

## 2. Current v1.0.0 Architecture
Pure zero-dependency Rust `NativeActivity` engine (`6,927` LOC):
- `src/math.rs` — `Vec2`, `Vec3`, `Mat4`, `Aabb`, `Rng`
- `src/font.rs` — 5×7 bitmap HUD font
- `src/textures.rs` — 64×64 procedural RGBA8 textures (7 materials)
- `src/audio.rs` — Procedural 22.05 kHz mono `AudioMixer` (12 voices)
- `src/audio_android.rs` — OpenSL ES ping-pong buffer queue backend
- `src/map.rs` — Single-box urban compound arena (`COMPOUND 07`) with destructible doors & breach panels
- `src/ballistics.rs` — 3 weapons (M4A1 ACR, M870, RPG-7) + Frag, gravity, wood penetration, concrete stopping
- `src/ai.rs` — 5-state bot FSM (`Patrol`, `SeekCover`, `Flank`, `Engage`, `Reload`)
- `src/app.rs` — Simulation state, wave combat loop, effects, `HudLayout`
- `src/renderer.rs` — Dynamic `libGLESv2.so` OpenGL ES 2.0 renderer, box-based bots & viewmodels
- `src/platform_android.rs` — `NativeActivity`, EGL 2.0 loader, basic multi-touch, lifecycle bridge
- `src/bin/desktop.rs` — Headless smoke runner (`mw3rust-sim`)

## 3. Known v1.0.0 Bugs & Gaps
1. **No same-finger FIRE + camera drag**: Touching FIRE locked `fire_id` only and ignored `ACTION_MOVE` deltas on that finger.
2. **Endless wave arena only**: Single-box `COMPOUND 07` instead of a connected 4-zone story campaign.
3. **No mission state machine / objectives / checkpoints / intel / extraction**.
4. **No persistent settings or customizable HUD editor**.
5. **No frame-rate limiter / monotonic pacing** (`eglSwapInterval(1)` only).
6. **Limited movement**: Missing sprint, tactical sprint, slide, lean left/right, tactical equipment.
7. **Limited arsenal**: Combined `M4A1 ACR` instead of distinct `M4A1` and `ACR` assault rifles.
8. **No killstreak / minimap / UAV / damage direction / headshot stats / accuracy tracking**.
9. **No OpenGL ES 3.0 negotiation or mipmaps / normal lighting / specular / ACES color grading**.
10. **Box-shaped enemy soldiers & boxy weapons**: Needed rounded/beveled/cylindrical mesh topology, helmets, goggles, plate carriers, gloves, kneepads, boots, articulated animation, and gloved first-person viewmodels.
11. **Missing HUD screens**: No Continue Mission, Mission Selection, Loadout, Settings, Customize HUD, Mission Complete stats screen, or Exit button.
12. **Audio limitations**: Single fixed volume, no category sliders, no radio/objective/heartbeat/material footstep/headshot distinction, no subtle pitch variation.
13. **Android lifecycle**: `on_window_created` / `on_pause` reset pointers and paused, but lacked saved state/checkpoint persistence, gyroscope support, and resolution scaling.
14. **GL texture/decal limits**: No persistent bullet-hole decals, shell casings, or graphics quality presets.

## 4. Dependencies Strategy
- **Retain**: Zero external Rust crates! Preserves fast Termux compilation, tiny APK size, zero supply-chain risk, and no NDK header / Gradle / `d8` dependency.
- **Native system libraries (dynamically loaded / linked)**: `libandroid.so`, `libOpenSLES.so`, `libEGL.so` (runtime), `libGLESv2.so` (GLES 3.0/2.0 runtime), `liblog.so` (runtime).
- **Avoid**: Bevy, macroquad, wgpu, heavy serialization crates.

## 5. New & Upgraded v2.0.0 Systems
| Module | Responsibility |
| --- | --- |
| `src/config.rs` | Versioned persistent settings + migration + `HudConfig` editor layout serialization/validation/atomic save |
| `src/save.rs` | Versioned campaign save & checkpoint system with atomic write & corrupt-save fallback |
| `src/input.rs` | Platform-independent `pointerId`-tracked multi-touch engine with **P0 same-finger FIRE + drag aim**, peek/ADS hold/tap, no global touch lock |
| `src/pacing.rs` | Monotonic frame pacer (`25`/`30`/`40`/`60` FPS) using `clock_nanosleep` on Linux/Android |
| `src/mission.rs` | `OPERATION BROKEN IRON` 12-state mission machine, waypoints, radio subtitles (`OVERLORD`), slow-mo `0.35x` breach, intel terminal, extraction, mission rating & stats |
| `src/geometry.rs` | Rounded/beveled/cylindrical mesh primitives, detailed human-proportioned tactical soldier + skeletal animation poses, detailed 3D first-person viewmodels + gloved hands, environment props (armored truck, burnt cars, sandbags, intel terminal, flare, furniture) |
| `src/map.rs` | Connected 4-zone campaign map (Insertion Alley → Market Courtyard w/ flanking alley & observation deck → Safehouse Breach interior → Extraction Point w/ green flare) |
| `src/ballistics.rs` | Distinct data-driven `M4A1`, `ACR`, `M870`, `RPG-7`, `Frag`, `Flash/Smoke`, range falloff, cover penetration, decals, stats |
| `src/ai.rs` | 12-state tactical AI (`Idle`..`Eliminated`), zone activation, alert squad comms, cover/flank, animation blend states |
| `src/textures.rs` | 128×128 procedural PBR-inspired albedo + normal/bump maps (12 materials) |
| `src/audio.rs` & `src/audio_android.rs` | 5-category mixer, distance attenuation, randomized shot variations, radio static, heartbeat, headshot ping, material footsteps, ambient bed |
| `src/renderer.rs` | GLES 3.0/2.0 shader with normal relief, Blinn-Phong specular, 4 bounded dynamic lights, atmospheric fog, ACES-style color grading, mipmaps, frustum culling, decals, casings, original tactical glass HUD, HUD editor, all menus |
| `src/platform_android.rs` | GLES 3.0 context negotiation w/ ES 2.0 fallback, swap interval + `FramePacer`, app-private storage (`internal_data_path`), optional `ASensorManager` gyroscope (default OFF), resolution scaling |

## 6. Build, Test & Release Strategy
1. Run `cargo fmt --check`, `cargo check --all-targets`, and `cargo test --lib` covering input, HUD, settings, save, mission, combat, AI, pacing, textures, and audio.
2. Build ARM64 release `libmw3rust.so` (`opt-level = "z"`, `lto = true`, `strip = true`, `debug = false`, `panic = "abort"`, `codegen-units = 1`).
3. Package, 16 KB align, sign, and verify `dist/MW3rust-v2.0.0.apk`.
4. Update `V2_CHANGELOG.md`, `V2_TEST_REPORT.md`, and `V2_KNOWN_ISSUES.md` with exact measured results.
5. Run `cargo clean` after preserving the signed APK.
6. Commit to `MW3rust`, push to `origin/main`, tag `v2.0.0`, publish GitHub Release `v2.0.0` with `MW3rust-v2.0.0.apk` attached, and verify remote URLs.
