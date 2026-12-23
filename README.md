# MW3rust

A lightweight, playable 3D tactical FPS inspired by **Call of Duty: Modern Warfare 3**, written in **pure zero-dependency Rust** with hardware-accelerated **OpenGL ES 2.0** (dynamically loaded at runtime via `dlopen`) and real-time **OpenSL ES** procedural audio.

No Bevy, no heavy engine bloat, no external textures or audio files — all 3D geometry, PBR-inspired textures, HUD icons, launcher icons, and sound effects are generated procedurally in code for fast compilation, tiny APK size, and smooth Android ARM64 performance.

## Credits

- Created for **@dumxib**
- Built with Rust + Android `NativeActivity`

## Features

### Urban Compound Arena (`COMPOUND 07`)
- Central **multi-room tactical house** with interior dividers, windows, doorways, and parapet roof.
- **Destructible wooden doors** (damaged by bullets, shattered by explosions).
- **Marked breachable wall panels** (amber hazard borders + stenciled X — blast open new flanking routes with RPGs or Frag grenades!).
- **Concrete Jersey barriers** and perimeter walls that completely stop bullets.
- **Wooden crates** that allow bullet penetration with reduced damage.
- Steel oil drums, corner guard structures, and tactical alleyways on all four sides.

### Weapons & Ballistics
1. **M4A1 ACR** — Automatic assault rifle (30/150), crisp ADS zoom, recoil kick, wood penetration.
2. **M870 Breacher** — Pump-action shotgun (8/32), 8-pellet spread, animated pump slide, close-range enemy knockback.
3. **RPG-7** — Rocket launcher (1/4) with gravity arc, smoke trail, dynamic explosion lighting, blast radius falloff, and structural breaching.
4. **Frag Grenade** — Arc trajectory, wall/ground bouncing, fuse timer, blast radius destruction (refilled each wave).

Ballistics simulation includes:
- Real **bullet gravity** drop over distance.
- **Wood/door/breach-panel penetration** retaining reduced damage (`0.52x–0.65x`).
- **Concrete & metal stopping** bullets with impact dust/sparks.
- **Headshot multiplier** (`1.8x`) and visible tracers.

### Enemy AI & Wave Combat
- Tactical AI FSM with **Patrol**, **SeekCover**, **Flank**, **Engage**, and **Reload** states.
- Line-of-sight checks respecting live doors and newly breached walls.
- Wave-based escalation with progressive health/ammo/frag resupply.
- Enemy muzzle flashes, incoming tracers, hit-flash reactions, and distance-attenuated enemy gunfire.

### Procedural Audio (OpenSL ES, 22.05 kHz Mono)
- Synthesized gunshots (rifle, shotgun boom + pump rack, RPG whoosh)
- Explosions with sub-bass sweep and debris crackle
- Reload clicks, footsteps, iconic double-tick hitmarker, kill confirm chime
- Wood splinter breaks, grenade pin/bounce, wave start horn, player hurt, UI clicks

### Minimalist MW3-Inspired HUD & Screens
- Dynamic crosshair that expands on movement/recoil and shrinks during ADS
- Hitmarker `X` (white hit / red kill)
- Health bar + pulsing red damage vignette
- Weapon name, ammo counter, frag count, reload progress bar
- Wave counter, hostiles remaining, score, fading killfeed
- Pause & Restart touch buttons
- **Start screen** (with live orbiting 3D arena camera), **Gameplay HUD**, **Pause menu**, **Game Over stats**, and **Credits screen (`@dumxib`)**

## Controls

### Android Touch (Multi-Touch)
- **Left virtual joystick**: Move / strafe
- **Right screen drag**: FPS camera aim
- **FIRE**: Shoot (hold for auto on ACR)
- **ADS**: Aim Down Sights (zoom + tight spread)
- **RLD**: Reload
- **JMP**: Jump
- **CRCH**: Toggle crouch
- **SWP**: Cycle weapon (`ACR` → `M870` → `RPG-7`)
- **FRG**: Throw Frag grenade
- **Pause (`||`) / Restart (`R`)**: Top-right buttons

### Desktop / Keyboard
- `W` / `A` / `S` / `D`: Move
- `Space`: Jump · `C`: Crouch · `R`: Reload · `Q`: Switch weapon · `G`: Throw Frag · `Esc`: Pause
- Note: Core game simulation exposes unified `InputState` (`move_axis`, `look_delta`, `fire`, `ads`, etc.) and includes a headless smoke runner (`cargo run --bin mw3rust-sim`).

## Build & Test Instructions

### Requirements
- Rust toolchain with `aarch64-linux-android` target
- `aapt2`, `apksigner`, `keytool`, `readelf`, `python3`
- Android SDK platform jar (`android.jar`, API 35)
- Signing keystore (`~/.android/mw3rust.keystore` + password file)

### 1. Check & Test Core Logic
```bash
cargo check --all-targets
cargo test --lib
```
Runs unit tests verifying bullet gravity, concrete stopping, wood penetration damage reduction, door & breachable panel destruction, rocket blast falloff, wave spawning, weapons, and procedural audio rendering.

### 2. Build Signed Android ARM64 Release APK
```bash
chmod +x scripts/build_apk.sh
./scripts/build_apk.sh
```
Output: `dist/MW3rust-v1.0.0.apk` (16 KB page-aligned for Android 15+, signed with PKCS12 keystore).

### Release Profile (`Cargo.toml`)
```toml
[profile.release]
opt-level = "z"
lto = true
strip = true
debug = false
panic = "abort"
codegen-units = 1
```

## Architecture Note

The prompt originally suggested `macroquad` (preferred), `three-d`, or `wgpu`. Because this Termux build host does not include the Android NDK, Gradle, `d8`/`dx`, or GLES dev headers needed to cross-compile those crates into an APK (and installing them would consume several GB of limited storage), **MW3rust** uses a pure zero-dependency Rust `NativeActivity` engine with dynamically loaded OpenGL ES 2.0 (`dlopen("libGLESv2.so")` / `libEGL.so`) and OpenSL ES audio. This keeps compilation fast, dependencies at zero, and the final signed APK at ~0.53 MB (557,587 bytes).

## License

MIT License — see [LICENSE](LICENSE).
