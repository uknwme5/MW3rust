# MW3rust v2.2.0 — Vivo T2x 5G Device QA & Visual Validation

Install-ready APK: `dist/MW3rust-v2.2.0.apk` (signed v2+v3, `arm64-v8a`, 16 KB page-aligned, release build with `opt-level="z"`, LTO, stripped).

Install: `adb install -r dist/MW3rust-v2.2.0.apk` (or open the APK on device).
Capture logs: `adb logcat -s MW3rust:I MW3rust:E` (filter by tag `MW3rust`).

---

## 1. Manual QA checklist (Vivo T2x 5G)

Work through in order; record PASS / FAIL / notes per item.

| # | Test | Expected behaviour |
|---|------|--------------------|
| 1 | App launch & loading | App opens in landscape without black screen, crash, or long freeze. logcat shows `Renderer initialized; rendering campaign`, `models: loaded ...`, `Loaded 6 bundled model textures`, `Shadow map initialised`. |
| 2 | Main menu rendering | `MW3RUST` title, menu buttons, 3D background scene visible; no garbled text or missing icons. |
| 3 | Campaign & mission loading | Tap `CAMPAIGN` → Zone 1 Insertion Alley starts with `OVERLORD` radio subtitle, objective header, floating diamond waypoint, armored truck and barriers visible. |
| 4 | Soldier model visibility & orientation | Enemy soldiers are full human figures (helmet, vest, rifle), standing upright on the ground facing the player/alley, not lying sideways, not microscopic or giant. Death animation falls forward/sideways onto ground. |
| 5 | Weapon viewmodel positioning | Equipped weapon sits in lower-right with gloved hands/forearms connected; does not clip through walls; ADS centers the optic near screen center; switching M4A1 → ACR → M870 → RPG shows 4 distinct models. |
| 6 | Texture & material rendering | Concrete, brick, asphalt, wood, sandbag and metal surfaces show detail and normal relief without pink/black/white missing-texture artifacts, extreme stretching, or flickering. Soldier uniform and weapon metal/polymer use their bundled albedo/normal textures. |
| 7 | Ammo crate, sandbag & oil drum visibility | Green/olive reinforced ammo crates (near insertion truck, courtyard, safehouse, extraction), stacked sandbag walls, and ribbed oil drums are visible with correct scale — not floating, sunk into the floor, or inside collision walls. |
| 8 | Lighting & directional shadows | Clear sun-lit vs shaded sides on buildings; shadows extend away from the sun direction; soldiers and props cast visible ground shadows; no acne stripes or detached floating shadow silhouettes. Verify under Low/Medium/High graphics preset (Low disables shadows by design). |
| 9 | Touch controls & multi-touch | Left joystick moves; dragging FIRE aims while continuously firing; simultaneous move + fire+drag + ADS + reload + jump + crouch + sprint + grenade + interact works; no stuck buttons after lifting fingers. |
| 10 | Audio playback | Gunshots, reload clicks, footsteps, hitmarkers, explosions, radio chirps, and ambient bed audible; 5 audio category sliders in Settings affect their respective sounds. |
| 11 | Save/checkpoint functionality | Reaching a checkpoint shows `CHECKPOINT SAVED`; `CONTINUE MISSION` on main menu restores the checkpoint with 100 HP and spawn protection; `RETRY CHECKPOINT` after death works. |
| 12 | Performance stability | Gameplay stays responsive with no progressive slowdown, heat-throttling collapse, or texture pop-in over several minutes. Target stable 30 FPS baseline (Graphics Preset Low/Medium if needed). |
| 13 | Returning to menu | Pause → Main Menu, and Mission Complete / Game Over → Main Menu, return cleanly; restarting a mission does not crash or duplicate enemies. |

---

## 2. Screenshot capture checklist for visual inspection

Capture landscape screenshots at these exact moments so each class of defect can be diagnosed:

| # | Scene / screen | What it detects |
|---|----------------|-----------------|
| S1 | Main menu (3D background) | Overall lighting, fog, tone mapping, GLES shader correctness |
| S2 | Zone 1 immediately after insertion (looking down alley at patrol) | Soldier scale/orientation, ground contact, rifle pose, sun shadows, texture tiling |
| S3 | Zone 1 close-up of an enemy soldier (approach within ~4 m) | Helmet/goggles/plate carrier/MOLLE detail, texture mapping, normal relief, UV distortion, weapon-in-hands alignment |
| S4 | First-person viewmodel — M4A1 hip-fire | Weapon/hand scale, position, clipping, texture/material quality |
| S5 | First-person viewmodel — M4A1 ADS | Optic alignment with crosshair, barrel position |
| S6 | Weapon switch — ACR, M870, RPG (one shot each) | Per-weapon model distinctness, gloved hands, scale consistency |
| S7 | Zone 1 armored truck + nearby ammo crate + oil drum | Prop scale, floating/buried objects, prop-vs-collision alignment |
| S8 | Zone 2 courtyard with sandbag wall and burnt cars | Sandbag model scale/height vs collision block, shadow direction, texture variation |
| S9 | Zone 3 safehouse interior (tactical lights) | Indoor lighting, shadows, ammo crate placement, absence of z-fighting or dark/black surfaces |
| S10 | Zone 3 breach explosion / slow-mo moment | Particle FX, debris, open doorway geometry, no black frames |
| S11 | Zone 4 extraction flare with green smoke | Emissive/green light, fog, smoke particles, HUD overlay legibility |
| S12 | HUD with multiple touch controls active | Button layout, no overlapping controls, text legibility, FPS readout |
| S13 | Mission Complete stats screen | Rating, stats, no clipped or garbled text |
| S14 (optional) | Low vs High graphics preset comparison in same spot | Shadow on/off behaviour, resolution scale, fog/specular differences |

Please attach screenshots with the label (S1…S14) and note device temperature / whether charging was enabled.

---

## 3. Optional development diagnostics build

Normal release builds have diagnostics compiled out (zero overhead). To build a QA APK with on-screen frame-time, memory (VmRSS), asset-count/error, and GLES diagnostics:

```sh
cargo build --release --lib --features dev_diagnostics
# then package via scripts/build_apk.sh (or temporarily pass --features in the build script)
```

With this feature enabled, an extra cyan `DIAG` line appears under the HP/FPS readout in-game, and logcat emits `DIAG fps=… frame_ms=… rss_kb=… gl=…` every 5 seconds. Asset load errors are always logged under the `MW3rust` logcat tag (`models: failed to load …`).

## 4. Known risks to watch for on device

- **GLES precision on PowerVR**: shader stages declare explicit `mediump` for shared symbols; v2.0.4 verified ES 3.0/2.0 shader linking on the device's GE8300, but v2.2.0 added shadow & per-material texture uniforms — watch logcat for `Program link failed`.
- **AAssetManager reads**: if assets fail to load from the APK, logcat will show `models: failed to load …` and the game falls back to procedural geometry (no crash). Confirm `Loaded 6 bundled model textures` appears.
- **Shadow map on Medium/High**: 256×256 colour-encoded depth FBO; if unsupported on a driver, shadows silently disable with `Shadow map FBO incomplete` in logcat.
- **Performance**: 8 loaded models + 6 512×512 textures increase GPU memory and per-frame draw calls versus v2.1.0; use Low/Medium preset if frame pacing drops below 30 FPS.
