# Discore

A native Discord client for Windows, built in Rust with egui and wgpu.

> [!WARNING]
> Unofficial and not endorsed by Discord. It talks to Discord's normal user gateway and
> REST endpoints with your existing account. Automating a normal account outside Discord's
> official OAuth2/bot API is against Discord's Terms of Service and can put the account at
> risk.

## What is here

- Native voice channels, DM calls, camera and screen sharing.
- DAVE end-to-end encrypted voice and stream transports.
- A bounded live-share HUD with viewer count, target bitrate and sender counters.
- A 2.5 Mbps starting stream rate that ramps toward a 9 Mbps cap, with loss and RTT
  feedback.
- Hardware H.264 encoding through Media Foundation, preferring the AMD encoder on hybrid
  GPUs.
- Themes, keybinds, a local message cache and the usual Discord text features.
- A bounded extension host for themes and sandboxed Wasm plugins. The catalog is read from
  this repository and every package is hash-verified before installation.

## Build

Prerequisites on Windows x64:

- Rust 1.99.1 through rustup
- Visual Studio C++ build tools, Windows SDK, CMake, Git, NASM and LLVM (libclang)
- WebView2 Runtime

From this directory:

```powershell
$env:PATH = "C:\Program Files\Git\cmd;C:\Program Files\CMake\bin;C:\Program Files\LLVM\bin;C:\Program Files\NASM;" + $env:PATH
$env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
cargo build --release -p discore --no-default-features
```

The executable is `target/release/discore.exe`.

For an offline UI preview:

```powershell
cargo build -p discore --features demo
target\debug\discore.exe --demo --demo-voice
```

## Data and login

Discore uses `%LOCALAPPDATA%\discore` and the Windows Credential Manager service
`app.discore.desktop`. The first launch starts with a fresh login.

## Licence

Discore is distributed under the MIT OR Apache-2.0 terms. The copyright and licence notices
for Discore and its bundled open-source components remain in `LICENSE-MIT`,
`LICENSE-APACHE` and `THIRD_PARTY_NOTICES.md`.

Discord is a trademark of Discord Inc. Discore is not affiliated with Discord Inc.
