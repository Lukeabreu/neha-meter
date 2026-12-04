# Neha Meter

DPS meter for **Aion2**, written in Rust with Tauri 2 and Svelte. The interface is the one from [LOA Logs](https://github.com/snoww/loa-logs) (GPL-3.0), adapted to Aion2 with a purple theme.

## Current state

This is not a validated live meter yet: the app runs in **demo mode**, with synthetic events.

Already implemented:

- Rust backend split into capture, protocol and aggregation (private neha-core repository) plus the Tauri app;
- Windows capture with WinDivert in passive `sniff + recv_only` mode, without Npcap;
- JSONL segment replay for development without the driver;
- per-flow TCP reassembly, with retransmissions, overlaps and memory limits;
- Aion2 framing with minimal LEB128 and recursive LZ4 bundles;
- incremental aggregation of damage, DPS, crits, crit damage, front and back attacks and highest hit, per player and per skill;
- LOA Logs overlay fed by core snapshots every 200 ms: conditional columns, per-skill breakdown, pause and reset;
- Aion2 class icons and colors, editable in Settings > Colors;
- two windows, as in LOA Logs: the meter overlay and the logs/settings window, plus a tray icon;
- versioned export envelope with snapshot and canonical events.

Opcodes, identity and live aggregation still need fixtures and validation against the game on Windows. History, statistics, global shortcuts and upload have no backend yet.

## Requirements

- Rust 1.90 or newer;
- Node.js 24 or newer and npm 11;
- the [Tauri 2](https://v2.tauri.app/start/prerequisites/) dependencies for your system;
- for live capture on Windows: the official `WinDivert.dll` and `WinDivert64.sys` package, and running as administrator;
- to compile the Windows adapter: `WINDIVERT_PATH` pointing to the `x64` folder of the official package.

**No Npcap does not mean no driver.** The chosen backend uses the WinDivert driver. Distribution and elevation will be handled before the first live release.

## Development

```sh
npm install
npm run tauri dev
```

Checks:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
npm run build
```

Check specific to the Windows adapter, in the neha-core repository:

```powershell
$env:WINDIVERT_PATH = "C:\path\WinDivert-2.2.2-A\x64"
cargo check -p neha-capture --target x86_64-pc-windows-msvc
```

## Structure

Capture, protocol and aggregation live in the private [neha-core](https://github.com/Lukeabreu/neha-core) repository, consumed as a git dependency pinned by `rev` in `src-tauri/Cargo.toml`. A local build needs SSH access to it; to test a core change, publish it there and update the `rev`.

On GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)) access goes through a token: the `NEHA_CORE_TOKEN` secret holds a fine-grained PAT restricted to neha-core, with the `Contents: Read-only` permission. The job swaps the SSH URL for HTTPS only in the `cargo fetch` step; the rest of the build runs offline. Pull requests from forks do not receive the secret and run only the frontend checks.

```text
src-tauri/         desktop app, windows, tray and Tauri events
src/               adapted LOA Logs frontend (SvelteKit)
src/lib/neha/      snapshot adapter, Aion2 classes and flags
```
