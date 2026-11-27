# CommitCraft

CommitCraft is a dark desktop Git client for creatives. It visualizes branch history, lets you stage and commit changes or sync with Git remotes, and compares image revisions side by side, with an A/B slider, with onion skin, or with highlighted pixel differences. Build it with `cargo build --release` using Rust and system Git, then run `cargo run --release -p commitcraft-app -- /path/to/repository` or launch without a path and choose **Open repository…**. The file inspector includes an image version filmstrip and can restore a committed file. Downloading LFS objects requires Git LFS.

## Optional media features

Enable the video frame comparison and neutral studio thumbnails for OBJ and glTF models with:

```sh
cargo run --release -p commitcraft-app --features video,3d -- /path/to/repository
```

The `video` feature needs FFmpeg development libraries and libclang at build time. The `3d` feature needs a working graphics adapter at runtime. Both features are off by default. CommitCraft reads `project.craft` metadata from the selected Git revision.

Version tags trigger the [release workflow](.github/workflows/release.yml). It builds with both media features, makes macOS DMGs, a Windows MSI, and Linux AppImage and DEB packages, and publishes them with `SHA256SUMS.txt`. macOS signing uses `MACOS_DEVELOPER_ID` and an available signing identity. CI can import that identity using `MACOS_CERTIFICATE_P12` and `MACOS_CERTIFICATE_PASSWORD`.
