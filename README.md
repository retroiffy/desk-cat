# Desk Cat

Two tiny 8-bit cats, one ginger and one black, that live on your Windows desktop. They walk along the bottom of the screen, sit, groom themselves and nap.

Every so often they seek each other out and do one of three things:

- **Groom each other:** one licks the other's head, and sometimes they swap.
- **Play-fight:** they take turns pouncing and swatting.
- **Chase:** one runs after the other, and they swap roles whenever one is caught or cornered at the edge of the screen.

## Controls

- **Click** a cat to pet it.
- **Drag** a cat anywhere; it falls when you let go.
- **Right-click** a cat or the tray icon for Nap time, Start with Windows and Quit.

Picking up or petting a cat interrupts whatever the two are doing together.

It is a single native exe under 400 KB that uses around 15 MB of RAM.

## Build

Needs [Rust](https://rustup.rs). The project is pinned to the GNU toolchain in `rust-toolchain.toml`, so Visual Studio is not required.

```
cargo build --release
```

The app is `target\release\desk-cat.exe`.

## Editing the cats

The pixel art is in `src/sprites.rs` as text grids, one character per pixel. The same grids are used for both cats; only the colours differ. To check your changes, write every pose to an image:

```
target\release\desk-cat.exe --dump sprites.bmp
```

To watch one interaction over and over without waiting for it to come up:

```
target\release\desk-cat.exe --demo lick
target\release\desk-cat.exe --demo fight
target\release\desk-cat.exe --demo chase
```
