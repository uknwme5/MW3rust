# MW3rust v2.0.0 — Changelog

## v2.0.0 (2026-12-24)

### Added
- **OPERATION BROKEN IRON** connected 4-zone story campaign (`src/map.rs`, `src/mission.rs`):
  - Zone 1 — **Insertion Alley** (armored military truck, concrete Jersey barriers, patrol outpost, ruined flanking urban blocks).
  - Zone 2 — **Market Courtyard** (bombed street, burnt vehicle hulls, sandbags, shattered crates, stepped elevated observation deck, navigable east flanking alley with breachable shortcut).
  - Zone 3 — **Safehouse Breach** (multi-room interior, locked breachable entrance that alters real geometry & collision, cracked plaster walls, furniture, tactical lights, interactable Intel Terminal).
  - Zone 4 — **Extraction Point** (destroyed street, ambush cover, extraction zone with green smoke flare & proximity completion).
- **12-state validated mission state machine** (`MissionStart` → `Insertion` → `ObjectiveActive` → `PatrolCleared` → `ZoneTransition` → `BreachAvailable` → `BreachSequence` [`0.35x` slow-mo] → `InteriorClear` → `IntelAvailable` → `IntelSecured` → `ExtractionActive` → `MissionComplete`).
- **Radio dialogue & waypoints**: `OVERLORD` subtitles, floating world-space diamond objective markers with distance in meters, zone banners, checkpoint notifications.
- **P0 Multi-Touch Input System (`src/input.rs`)**: Tracked strictly by Android `pointerId` (never `pointerIndex`). Supports simultaneous joystick, **same-finger FIRE + camera drag aiming**, ADS (Hold/Tap), Lean L/R (Hold/Tap/Auto-ADS), Reload, Jump, Crouch, Slide, Frag, Tactical Smoke, Switch, Sprint, UAV Killstreak, Interact, and Pause with zero global touch lock.
- **Customizable HUD Editor (`src/ui.rs`, `src/config.rs`)**: Reposition, resize (scale slider), opacity slider, visibility toggle (mandatory controls protected), Save/Load/Reset Default, persisted atomically to app-private Android storage.
- **Persistent Versioned Settings (`src/config.rs`)**: FPS Limit (`25`/`30`/`40`/`60`), Graphics Preset (`Low`/`Medium`/`High`), 5 Audio category sliders, 6 Sensitivity multipliers, ADS Mode, Peek & Fire options, optional Gyroscope probe (default OFF), schema v1 → v2 migration, sanitization, and atomic temp→sync→backup→rename writes.
- **Versioned Save & Checkpoint System (`src/save.rs`)**: Atomic persistence with corrupt-save fallback and backup recovery.
- **Monotonic Frame Pacer (`src/pacing.rs`)**: `clock_nanosleep` precision pacing for `25`/`30`/`40`/`60` FPS limits alongside `eglSwapInterval`.
- **Upgraded Weapon Arsenal (`src/ballistics.rs`)**: Distinct `M4A1 CARBINE`, `ACR 6.8`, `M870 BREACHER`, `RPG-7 LAUNCHER`, `Frag Grenade`, and `Tactical Smoke`, with range falloff, cover penetration, shell casing ejection, and recoil/sway/ADS tuning.
- **Combat Feedback & Killstreak (`src/app.rs`)**: 4.0s health regeneration delay, low-health vignette + heartbeat audio, damage direction indicator, white/red hitmarkers, headshot badge + audio ping, persistent bullet decals, and 3-kill **UAV** radar sweep killstreak.
- **12-State Tactical Enemy AI (`src/ai.rs`)**: `Idle`, `Patrol`, `Alert`, `Detect`, `Investigate`, `TakeCover`, `Aim`, `Attack`, `Reload`, `Search`, `Flinch`, `Eliminated` with squad alert communication, zone activation, and distance culling.
- **Procedural Rounded 3D Geometry (`src/geometry.rs`)**: Human-proportioned tactical soldiers (helmet dome, goggles, plate carrier, shoulder pads, cylindrical limbs, kneepads, boots, rifle, death fall), gloved first-person viewmodels for all 4 weapons, armored truck, burnt cars, oil drums, intel terminal, flare, tables, sandbags, rubble.
- **128×128 Albedo + Normal Maps (`src/textures.rs`)**: 12 PBR-inspired procedural materials with Sobel-derived tangent-space normal maps.
- **Upgraded Renderer (`src/renderer.rs`)**: Dynamic OpenGL ES 3.0 negotiation with ES 2.0 fallback, mipmaps, per-pixel normal relief, Blinn-Phong specular, 4 bounded dynamic point lights, warm-to-slate atmospheric fog, ACES-inspired tone mapping, slow-mo desaturation, frustum culling, and original military tactical glass HUD icons.
- **5-Category Procedural OpenSL ES Audio (`src/audio.rs`, `src/audio_android.rs`)**: Master / SFX / Hitmarker / Environment / Radio sliders, randomized shot pitch, concrete/wood footsteps, radio chirp, objective chime, headshot ping, heartbeat, breach beep, smoke hiss, ambient urban wind bed.
- **Complete Menus (`src/ui.rs`)**: Main Menu (`Campaign`, `Continue Mission`, `Mission Select`, `Loadout`, `Settings`, `Customize HUD`, `Credits`, `Exit`), Pause Menu, Settings (4 tabs), HUD Editor, Mission Complete stats/rating screen (`@dumxib`), Game Over, Credits.

### Removed
- Removed old single-box endless-wave arena gameplay (`COMPOUND 07`).
