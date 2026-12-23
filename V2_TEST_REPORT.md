# MW3rust v2.0.0 — Test Report

## Separate Build & Verification Status
| Stage | Status | Details |
| --- | --- | --- |
| Host compilation (`cargo check --all-targets`) | PASS | Zero errors, zero warnings |
| Host unit tests (`cargo test --lib`) | PASS | `10 passed; 0 failed; 0 ignored` (0.59s) |
| Headless smoke runner (`cargo run --bin mw3rust-sim`) | PASS | Simulated 2.0s of `OPERATION BROKEN IRON` Zone 1 |
| Android ARM64 release build (`cargo build --release --lib`) | PASS | `libmw3rust.so` = `626,512` bytes, `LOAD align=0x4000` (LTO, `opt-level = "z"`, stripped) |
| APK packaging (`aapt2` + `zipalign.py`) | PASS | `dist/MW3rust-v2.0.0.apk`, 16 KB `.so` alignment verified (`offset=65536 align=16384`) |
| APK signing (`apksigner`) | PASS | Verified APK Signature Scheme v2 & v3 (RSA 2048) |
| APK badging | PASS | `com.uknwme5.mw3rust`, `versionCode='2'`, `versionName='2.0.0'`, `targetSdkVersion='35'`, `native-code: 'arm64-v8a'` |
| Formatting check (`cargo fmt --check`) | NOTE | Minor style line-wrapping diffs reported; no compilation issues |
| Physical device installation & testing (vivo T2x 5G) | NOT RUN | Automated CLI environment cannot run UI/ADB tests without explicit device testing request |

## Automated Unit Test Results (`cargo test --lib`)
1. `tests::breach_changes_actual_map_collision_state` — ok
2. `tests::bullet_gravity_concrete_stop_wood_penetration_and_falloff` — ok
3. `tests::combat_arsenal_regen_delay_and_uav_killstreak` — ok
4. `tests::frame_pacing_textures_geometry_and_audio_mixer` — ok
5. `tests::hud_layout_persistence_and_reset` — ok
6. `tests::mission_full_four_zone_progression_and_invalid_transitions` — ok
7. `tests::multitouch_fire_plus_drag_aim_same_finger` — ok
8. `tests::multitouch_four_simultaneous_fingers_and_release_order` — ok
9. `tests::save_checkpoint_and_corrupt_recovery` — ok
10. `tests::settings_persistence_migration_and_sanitization` — ok

## Artifact Verification
- **File**: `dist/MW3rust-v2.0.0.apk`
- **Size**: `717,334` bytes (`0.68 MB`)
- **SHA-256**: `d4567d0c8a28cc7d6af909f7274d2d11ff692d528a01999c89289579b8ef774b`
- **Signer**: `CN=MW3rust, OU=@dumxib, O=uknwme5, C=US`
- **Signer SHA-256**: `1f20e756b81637ab7ec1545af3d2ecfd741be87a74a9c7c8d2e2de5faa2ffe3a`
