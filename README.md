# MW3rust v2.1.0 — OPERATION BROKEN IRON

A lightweight, story-driven 3D tactical FPS inspired by **Modern Warfare 3 (2011)** campaign pacing and **Modern Warfare (2019)** material atmosphere, written in **pure zero-dependency Rust** with hardware-accelerated **OpenGL ES 3.0 / 2.0** (dynamically loaded at runtime via `dlopen`) and real-time 5-category **OpenSL ES** procedural audio.

No Bevy, no external crates, no bulky runtime bloat — all 3D geometry (rounded human soldiers, gloved viewmodels, armored vehicles, props), 128×128 albedo + tangent-space normal maps, tactical glass HUD icons, and layered sound effects are generated procedurally in pure Rust.

## Credits
- **@dumxib**
- Built with Rust + Android `NativeActivity`

## What's New in v2.0.4
- Fixed the PowerVR / strict-GLES **black screen root cause**: all shared uniforms/varyings now carry explicit matching `mediump` precision in both vertex and fragment stages (`uUnlit` previously failed `glLinkProgram` on PowerVR GE8300).
- Verified full renderer initialization and Start/Playing/Paused draws against the device's GLES 3.2 driver with zero GL errors in both ES 3.0 and ES 2.0 contexts.
- Hardened `NativeActivity` lifecycle: old EGL state is dropped before replacement, `Arc<Bridge>` reclaim is correct, pipe fds stay open until the game thread exits, window/input changes are reconciled by generation with serialized input attach/detach, and `onDestroy` cleans up with a bounded wait.
- Added resize handling, touch coordinate scaling for `resolution_scale < 1.0`, renderer retry + visible fallback clear, detailed EGL/GL logcat diagnostics, and a panic hook.

## What's New in v2.0.0

### Four-Zone Story Campaign: `OPERATION BROKEN IRON`
1. **Zone 1 — Insertion Alley**: Armored military truck insertion, concrete Jersey barriers, ruined urban canyon, patrol outpost, `OVERLORD` radio briefing.
2. **Zone 2 — Market Courtyard**: Bombed street, burnt vehicle hulls, sandbag emplacements, stepped elevated observation deck, and a **real navigable east flanking alley** with a breachable shortcut.
3. **Zone 3 — Safehouse Breach**: Multi-room interior with locked breachable wooden entrance (`0.35x` slow-mo breach sequence that modifies real geometry & collision), cracked plaster walls, furniture, tactical lights, and interactable **Intel Terminal**.
4. **Zone 4 — Extraction Point**: Destroyed urban street, ambush encounter, **green extraction smoke flare**, proximity completion, and stats/rating screen (`S`/`A`/`B`/`C`, `@dumxib`).

### P0 Multi-Touch Controls & Customizable HUD Editor
- Tracked strictly by Android **`pointerId`** (never `pointerIndex`).
- **Same-finger FIRE + camera drag**: holding FIRE fires continuously while dragging that same finger rotates yaw & pitch smoothly.
- Zero global touch lock: simultaneously move, fire+drag, ADS, reload, jump, crouch, slide, lean left/right, throw frag/smoke, switch weapons, sprint, trigger UAV killstreak, and interact.
- **Settings → Customize HUD**: drag, scale, adjust opacity, toggle visibility, Save/Load/Reset Default (persisted atomically in app-private storage).

### Weapon Arsenal & Combat Feedback
- **M4A1 Carbine** (automatic, balanced carbine with holographic optic)
- **ACR 6.8** (automatic, low-recoil precision rifle with armored red-dot)
- **M870 Breacher** (pump-action tactical shotgun, 8 pellets, animated pump slide)
- **RPG-7 Launcher** (explosive breaching rocket with gravity arc & smoke trail)
- **Frag Grenade** & **Tactical Smoke Canister**
- Gravity drop, range damage falloff, cover penetration (Wood/Door/BreachPanel/Plaster vs Concrete/Metal stopping), shell casing ejection, persistent bullet decals, 4.0s health regeneration delay, low-health vignette + heartbeat, damage direction indicator, white/red hitmarkers, headshot badge + audio ping, and 3-kill **UAV** radar sweep killstreak.

### Complete Menus & Persistent Versioned Settings
- **Main Menu**: Campaign, Continue Mission, Mission Select, Loadout, Settings, Customize HUD, Credits, Exit.
- **Settings** (accessible from Main Menu & Pause Menu):
  - **FPS Limit**: `25`, `30`, `40`, `60` FPS (monotonic `clock_nanosleep` frame pacer + swap interval hint)
  - **Graphics Preset**: `Low`, `Medium`, `High` (resolution scaling, mipmaps, specular, particle/decal caps, draw distance, filmic tone mapping)
  - **Audio**: Master, Gun/SFX, Hitmarker, Environment, Radio
  - **Sensitivity**: Free Look, Hip-Fire, ADS, Red-Dot, Iron Sight, Tactical Scope
  - **Controls**: ADS (`Hold`/`Tap`), Peek & Fire (`Enable`/`Disable`, `Hold`/`Tap`, `Auto-ADS on peek`), optional Gyroscope (default `OFF`)
- Versioned atomic saves (`settings.cfg`, `hud_layout.cfg`, `campaign.sav`) with v1→v2 migration and backup recovery.

## Build & Test
```bash
cargo check --all-targets
cargo test --lib
./scripts/build_apk.sh
```
Output: `dist/MW3rust-v2.0.4.apk` (ARM64 `arm64-v8a`, 16 KB page-aligned for Android 15+, signed with PKCS12 keystore).

## Documentation
- [V2_UPGRADE_PLAN.md](V2_UPGRADE_PLAN.md)
- [V2_CHANGELOG.md](V2_CHANGELOG.md)
- [V2_TEST_REPORT.md](V2_TEST_REPORT.md)
- [V2_KNOWN_ISSUES.md](V2_KNOWN_ISSUES.md)

## License
MIT License — see [LICENSE](LICENSE).
