# Neha Meter

DPS meter for **Aion2**, written in Rust with Tauri 2 and Svelte. The interface is the one from [LOA Logs](https://github.com/snoww/loa-logs) (GPL-3.0), adapted to Aion2 with a purple theme.

It reads game traffic passively on Windows through the WinDivert driver (no Npcap) and shows damage, DPS, crits and front/back attacks per player and per skill. Live decoding is experimental; without the driver or administrator rights the app falls back to a demo feed.

## Requirements

- Rust 1.90 or newer;
- Node.js 24 or newer and npm 11;
- the [Tauri 2](https://v2.tauri.app/start/prerequisites/) dependencies for your system;
- SSH access to the private [neha-core](https://github.com/Lukeabreu/neha-core) repository, which holds capture, protocol and aggregation;
- on Windows: `WINDIVERT_PATH` pointing to the `x64` folder of the official WinDivert 2.2.2 package, and running as administrator for live capture.

## Development

```sh
npm install
npm run tauri:dev
```

Checks:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
npm run build
```

`NEHA_TRACE=<capture.jsonl> npm run tauri:dev` replays a recorded capture on any platform. Captures come from the tray menu entry "Record Capture"; the log folder is one entry below it.

## Structure

```text
src-tauri/         desktop app, capture pipeline, windows, tray and Tauri events
src/               adapted LOA Logs frontend (SvelteKit)
src/lib/neha/      snapshot adapter, Aion2 classes and flags
```

neha-core is a git dependency pinned by `rev` in `src-tauri/Cargo.toml`; to test a core change, publish it there and update the `rev`. On GitHub Actions the `NEHA_CORE_TOKEN` secret (a read-only token restricted to neha-core) is used only in the `cargo fetch` step, and pull requests from forks run only the frontend checks.
