# MW3rust v2.0.0 — Known Issues & Environment Limitations

1. **Physical Device Testing**: No automated ADB/UI instrumentation is executed against the target vivo T2x 5G from this CLI session; sustained FPS, thermal throttling, battery drain, and on-device touch ergonomics require manual verification after installing `MW3rust-v2.0.0.apk`.
2. **External Asset Pipeline (glTF/GLB)**: Because the Termux build host omits heavy third-party asset toolchains and the project maintains a zero-dependency Rust architecture for compact APK size (~1 MB range), high-detail 3D meshes (human soldiers, weapons, armored vehicles, props) and PBR-inspired albedo/normal textures are generated procedurally in pure Rust at runtime rather than loaded from bundled `.glb` files.
3. **Android NDK / Gradle**: Build uses direct `cargo` ARM64 compilation + `aapt2` + custom 16 KB `zipalign.py` + `apksigner` (no Gradle/NDK headers needed).
