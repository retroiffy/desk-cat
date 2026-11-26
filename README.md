# Desk Cat

A tiny 8-bit ginger cat that lives on your Windows desktop. It walks along the bottom of the screen, sits, grooms itself and naps.

- **Click** the cat to pet it.
- **Drag** it anywhere; it falls when you let go.
- **Right-click** the cat or its tray icon for Take a nap, Start with Windows and Quit.

It is a single native exe of about 300 KB that uses around 11 MB of RAM.

## Build

Needs [Rust](https://rustup.rs). The project is pinned to the GNU toolchain in `rust-toolchain.toml`, so Visual Studio is not required.

```
cargo build --release
```

The app is `target\release\desk-cat.exe`.

## Editing the cat

The pixel art is in `src/sprites.rs` as text grids, one character per pixel. To check your changes, write every pose to an image:

```
target\release\desk-cat.exe --dump sprites.bmp
```
