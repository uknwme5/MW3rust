# MW3rust v2.0.4 — Test Report

## Verification Status
| Stage | Status | Details |
| --- | --- | --- |
| Host compilation (`cargo check --all-targets`) | PASS | Zero errors, zero warnings |
| Host unit tests (`cargo test --lib`) | PASS | `11 passed; 0 failed; 0 ignored` |
| Shader-link regression test | PASS | `renderer::tests::shader_stages_declare_matching_precision_for_shared_symbols` |
| Device GPU shader harness (PowerVR Rogue GE8300, GLES 3.2) | PASS | v2.0.3 shaders failed `glLinkProgram` (`Variable uUnlit has unmatched precision qualifier`); v2.0.4 links in ES 3.0 and ES 2.0 contexts |
| Device GPU full renderer smoke (`Renderer::new` + render Start/Playing/Paused) | PASS | Both ES 3.0 and ES 2.0 contexts: `glGetError=0x0`; fallback clear `glGetError=0x0` |
| Headless smoke runner (`cargo run --bin mw3rust-sim`) | PASS | Simulated 2.0s of `OPERATION BROKEN IRON` Zone 1 (20 shots fired) |
| Android ARM64 release build (`cargo build --release --lib`) | PASS | `libmw3rust.so` = `638,472` bytes, `LOAD align=0x4000` (16 KB) |
| APK packaging (`aapt2` + `zipalign.py`) | PASS | `dist/MW3rust-v2.0.4.apk`; `lib/arm64-v8a/libmw3rust.so` offset `65536`, align `16384` |
| APK signing (`apksigner`) | PASS | Verified v2 + v3 (RSA 2048), no v1; certificate SHA-256 `1f20e756…2ffe3a` |
| APK badging | PASS | `com.uknwme5.mw3rust`, `versionCode='6'`, `versionName='2.0.4'`, `targetSdkVersion='35'`, `native-code: 'arm64-v8a'` |
| Device install / touch UI automation | NOT AVAILABLE | Sandbox uid is permission-denied for `pm install`; `monkey` reports no window manager. Verified via direct device GLES driver harness instead. |
| Repo-wide `cargo fmt --check` | NOTE | Pre-existing formatting differences across untouched modules; modified/new files compile cleanly with zero warnings |

## Automated Unit Test Results (`cargo test --lib`)
1. `tests::breach_changes_actual_map_collision_state` — ok
2. `renderer::tests::shader_stages_declare_matching_precision_for_shared_symbols` — ok
3. `tests::bullet_gravity_concrete_stop_wood_penetration_and_falloff` — ok
4. `tests::combat_arsenal_regen_delay_and_uav_killstreak` — ok
5. `tests::frame_pacing_textures_geometry_and_audio_mixer` — ok
6. `tests::hud_layout_persistence_and_reset` — ok
7. `tests::mission_full_four_zone_progression_and_invalid_transitions` — ok
8. `tests::multitouch_fire_plus_drag_aim_same_finger` — ok
9. `tests::multitouch_four_simultaneous_fingers_and_release_order` — ok
10. `tests::save_checkpoint_and_corrupt_recovery` — ok
11. `tests::settings_persistence_migration_and_sanitization` — ok

## Black-Screen Root-Cause Evidence
- Device GLES stack: `GL_VERSION=OpenGL ES 3.2 build 1.15@6070602`, `GL_RENDERER=PowerVR Rogue GE8300`.
- v2.0.3 `FS_3D`: `precision mediump float;` + `uniform float uUnlit;` (mediump).
- v2.0.3 `VS_3D`: no default float precision (highp default) + `uniform float uUnlit;` (highp).
- Result on device driver: `program 3d ok=0 log=Variable uUnlit has unmatched precision qualifier in different shaders`.
- Consequence in app: `Renderer::new` returned `None`; `platform_android` never rendered or reported the failure, and swapped an unrendered black buffer indefinitely (invisible menu touches could also trigger Exit/Back).
- v2.0.4: explicit `mediump` on all shared uniforms/varyings → both 3D and 2D programs link; full render smoke passes with zero GL errors.

## Artifact Verification
- **File**: `dist/MW3rust-v2.0.4.apk`
- **Size**: `729,620` bytes (`0.70 MB`)
- **SHA-256**: `704c78eb8b48bba5fe6a2d1963c764195a44582848ced74b2c41489081df026d`
- **Signer**: `CN=MW3rust, OU=@dumxib, O=uknwme5, C=US`
- **Signer SHA-256**: `1f20e756b81637ab7ec1545af3d2ecfd741be87a74a9c7c8d2e2de5faa2ffe3a`
