# MW3rust — Original 3D Model Asset Pipeline

**STATUS: ORIGINAL 3D ASSETS BUNDLED (v2.2.0).** All `.obj`, `.mtl`, and PNG
texture files in this folder are original assets generated from scratch by
`tools/gen_assets.py` (Python 3 + Pillow). No third-party or copyrighted
models/textures were downloaded or copied.

On Android, `NativeActivity` publishes `AAssetManager` and `src/models.rs`
reads these files directly from inside the APK (`AAssetManager_open`), then
decodes albedo/normal PNGs via the `png` crate and binds them per-material in
`src/renderer.rs`. Missing files gracefully fall back to procedural geometry.

Regenerate with: `python3 tools/gen_assets.py`

## Bundled original assets

| Model | Triangles | Purpose |
| --- | --- | --- |
| `enemy_soldier.obj` | 2,108 | Tactical soldier: helmet, goggles, NVG mount, plate carrier, MOLLE pouches, radio, articulated limbs, kneepads, boots, gloves, rifle |
| `m4a1_fp.obj` | 996 | M4A1 Carbine + gloved hands/forearms, rail handguard, open holo optic, curved magazine, flash hider |
| `acr_fp.obj` | 816 | ACR 6.8 + gloved hands/forearms, FDE receiver, open armored reflex optic |
| `m870_fp.obj` | 1,068 | M870 Breacher + gloved hands/forearms, ribbed pump, shell saddle |
| `rpg_fp.obj` | 944 | RPG-7 + gloved hands/forearms, wooden heat shield, PG-7VL warhead |
| `sandbag_wall.obj` | 1,584 | Stacked burlap sandbag emplacement |
| `ammo_crate.obj` | 132 | Reinforced military ammunition crate |
| `oil_drum.obj` | 384 | Ribbed steel fuel drum with bung caps |

Textures (512×512 albedo + Sobel-derived tangent-space normal PNG):
`soldier_albedo.png` / `soldier_normal.png`, `weapon_albedo.png` /
`weapon_normal.png`, `prop_albedo.png` / `prop_normal.png`.

---

## Exact file paths to drop in

| File | Used for | Notes |
| --- | --- | --- |
| `assets/models/enemy_soldier.obj` | All enemy soldiers (MW3-style tactical soldier) | + `enemy_soldier.mtl` + textures |
| `assets/models/enemy_soldier.mtl` | Soldier materials | Standard Wavefront MTL |
| `assets/models/m4a1_fp.obj` | First-person M4A1 Carbine + gloved hands/arms | + `m4a1_fp.mtl` + textures |
| `assets/models/m4a1_fp.mtl` | M4A1 materials | Distinct metal / polymer / fabric |
| `assets/models/acr_fp.obj` | First-person ACR 6.8 + gloved hands/arms | + `acr_fp.mtl` + textures |
| `assets/models/acr_fp.mtl` | ACR materials | FDE/tan polymer + anodized metal |
| `assets/models/m870_fp.obj` | First-person M870 Breacher + gloved hands/arms | + `m870_fp.mtl` + textures |
| `assets/models/m870_fp.mtl` | M870 materials | Ribbed pump + blued steel + stock |
| `assets/models/rpg_fp.obj` | First-person RPG-7 + gloved hands/arms | + `rpg_fp.mtl` + textures |
| `assets/models/rpg_fp.mtl` | RPG materials | Olive steel + wood heat shield |

Texture files (`*_albedo.png`, `*_normal.png`, etc.) referenced by `map_Kd` and
`map_Bump` in the `.mtl` go in the same folder. Placeholder slots are already
wired to `ModelBundle` in `src/models.rs`; a missing file simply leaves the
legacy mesh active for that slot.

---

## Coordinate / scale conventions (important)

- **Units: metres, Y-up, right-handed.** Matches the engine's `Mat4` and `Vec3`.
- **Enemy soldier:** origin at the feet (`y = 0`), facing **-Z** at `yaw = 0`.
  Total height **1.75 m – 1.82 m**. Scale meshes from cm/mm exporters before
  export. The renderer applies `translate(bot.pos) * rotate_y(bot.yaw) *
  rotate_x(death_tilt + flinch)`; the `.obj` itself should be in a neutral
  standing/aiming pose.
- **First-person viewmodels:** origin at the weapon's centre of mass, barrel
  pointing **-Z**, hands/forearms extending toward **+Z** (toward the camera).
  Keep total length ≈ **0.70 m – 0.85 m** and place the optic eye-point near
  `(0, 0.095, 0.01)` so ADS lines the reticle up with screen centre when the
  renderer applies its ADS transform. Include both forearms and tactical
  gloved hands gripping the handguard and pistol grip in the same `.obj`.

---

## Polygon & texture specs (Android ARM64 / vivo T2x 5G budget)

| Asset | Triangle budget | Texture budget |
| --- | --- | --- |
| `enemy_soldier.obj` | 4,000 – 12,000 tris | 1–2 × 1024×1024 albedo + normal (atlas preferred) |
| `m4a1_fp.obj` / `acr_fp.obj` / `m870_fp.obj` / `rpg_fp.obj` | 3,000 – 10,000 tris each | 1 × 1024×1024 albedo + normal + roughness/metal per weapon |

- Keep total `assets/models/` under **~25 MB** to avoid APK bloat.
- Use **PNG** (or JPEG albedo + PNG normal) with power-of-two dimensions.
- `.mtl` conventions:
  - `Kd <r> <g> <b>` — albedo colour (also baked into vertex colour so the
    model is visible even without textures).
  - `Ks <r> <g> <b>` — specular; the loader derives `metallic` and `roughness`
    from `Kd`/`Ks` to separate matte fabric from metallic receivers/barrels.
  - `map_Kd <albedo.png>` — diffuse/albedo texture (bound to `uTex`).
  - `map_Bump <normal.png>` — tangent-space normal map (bound to `uNormTex`;
    `tobj` accepts `map_Bump`, `map_bump`, or `bump` — **not** `map_Norm`).
- Triangulated or quad faces both work (`LoadOptions { triangulate: true,
  single_index: true }`). Include vertex normals (`vn`) and UVs (`vt`).

---

## Required modelling detail (per the directive)

- **Enemy soldier:** FAST/MICH ballistic helmet with NVG mount, goggles,
  headset/balaclava; plate carrier with magazine pouches, radio, shoulder pads;
  connected shoulders/elbows, tactical gloves, cargo pants, hard-shell kneepads,
  lace-up combat boots; AK-47 or M4A1 held firmly in both hands.
- **M4A1 / ACR:** sculpted upper/lower receiver, brass deflector, charging
  handle, forward assist, Picatinny rail handguard, gas block, birdcage flash
  hider, curved 30-round magazine (separate mesh group named e.g. `magazine`
  so reload animation can detach it), holographic/red-dot optic with translucent
  tinted glass and glowing red reticle.
- **M870:** ribbed pump fore-end, cylindrical barrel + mag tube, ejection port,
  tactical stock.

**Licensing:** only drop in CC0 / CC-BY / royalty-free assets whose licence you
can attribute. No unverified web models were bundled here.
