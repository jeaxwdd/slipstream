# Working on Slipstream

Bug reports and ideas are welcome as [issues](https://github.com/jeaxwdd/slipstream/issues). Please say which Windows version, graphics card and game it was. Slipstream is not open source in the usual sense: read the [license](LICENSE.txt) before you reuse anything.

## Build

You need Windows 10 or 11, [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the Visual Studio C++ build tools.

1. Put a shared LGPL build of FFmpeg 9.1 (`ffmpeg.exe` and its DLLs) in `src-tauri/ffmpeg`. It is not in this repository because of its size. The releases contain the build that was tested.
2. To try the app: `cd src-tauri`, then `cargo run --release --features tauri/custom-protocol`.
3. Tests: `cargo test --release` in `src-tauri` and in `setup`. The second one needs a finished app installer.
4. `build.ps1` makes the installer and the setup. It needs the signing key; without one, set `createUpdaterArtifacts` to `false` in `src-tauri/tauri.conf.json` and build with `npx @tauri-apps/cli@2 build`.

## Where things are

| Path | What |
| --- | --- |
| `src-tauri/src` | The core: boost, game settings, recording, tools |
| `src-tauri/data/games.txt` | The 2000 games: Steam id, type, anti-cheat, name |
| `ui` | The page, the setup page, texts in `ui/lang` |
| `setup` | The setup window that people download |

## Publish an update

1. Raise the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `setup/tauri.conf.json`, `setup/Cargo.toml` and the About page in `ui/app.js`. Write `docs/releases/v<version>.md`.
2. Run `build.ps1`, then deploy the website. The site publishes `update/slipstream.json`, and every running copy shows the update button within an hour.
