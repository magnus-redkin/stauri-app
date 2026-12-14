# Stauri (Status client on Tauri)

[`README_ru.md`](README_ru.md)

**Stauri** is a lightweight client for the Status ecosystem — an actively growing
alternative to the official `status-desktop`.

It runs `status-go` as a **library inside its own process**: no child process, no local
port for the backend, no separate service to keep alive. The same Rust code drives
desktop and Android. The interface is **Tauri + Svelte 5** (any frontend framework would
do), chosen over the Nix/QML toolchain of `status-desktop` for **fast iteration**: one
command starts the app, one test run covers the logic.

## On top of `status-go`

The engine is **vanilla upstream** `status-go`, pinned at commit `5b5dca4b3`. There is no
fork and no patch of ours any more: the one change Stauri needed — `CloseAccounts`, so a
host can reopen the account database when it switches networks — was accepted upstream in
[status-im/status-go#8106](https://github.com/status-im/status-go/pull/8106). Nothing in
the library is Stauri-specific.

## Core

- **A Rust core holds what must not escape it.** Cryptography and every call into
  `status-go` live in [`src-tauri/src/core/`](src-tauri/src/core/): the PIN envelope
  (Argon2id + AES-GCM), the seed phrase, pairing, the RPC forwarder. Everything else is
  business logic and could be written in any language — Nim, Go, Rust.
- **The network is chosen before sign-in.** Mainnet or a testnet is picked on the entry
  screen, and each network has its own data directory (`.../mainnet/`,
  `.../sepolia/`). Changing the network means using another profile; profiles, history
  and keystores never mix.
- **A protected local contour.** The backend runs in-process; the only surface it exposes
  is a loopback RPC forwarder with a secret kept in a `0600` file, never logged and never
  printed.
- **A signature never leaves Rust.** A page or a plugin names an *intent*; the hash, the
  password and the signed bytes stay in the core.
- **Explicit layer boundaries.** `.github/CODEOWNERS` requires review for every change in
  the core, and `core/surface.rs` fails if the set of core files or the command surface
  changes silently.
- **Decisions are documented where they live.** A module's `//!` header explains why it
  exists and what it refuses to do; `docs/` holds the longer arguments.

## Plugins

Stauri has **two capabilities of its own — messages and the wallet — and a plugin system
around them.** A plugin (a dApp) is written in any language, compiled to wasm, and does
not have to be Tauri: Market is Rust, Notes and ENS are Nim.

- **A plugin receives Stauri's capabilities** through host functions with explicit
  permissions and a confirmation dialog where it matters. Today that is the notes log,
  its own storage, ENS registration and the wallet's read-only data; sending messages as
  a plugin is the next host function.
- **An arbitrary dApp gets the wallet automatically and no messages.** A page opened in a
  dApp window finds `window.ethereum` before its own scripts run: EIP-1193 and EIP-6963,
  consent per origin with an account chooser, `personal_sign`, `eth_sendTransaction`, and
  `eth_signTypedData_v4` with a rendered EIP-712 summary. It never sees the password, the
  key, or a way to sign bytes of its own choosing.

That makes Stauri a **protected platform for plugins**:

- the manifest is fetched over HTTPS, and the module and UI bundle are checked against
  their SHA-256 before anything is written;
- the module runs in a wasm sandbox with WASI off, no network, no files, only the host
  functions its manifest declares, and limits on fuel, memory and time;
- the plugin UI is served from a loopback server on an isolated origin with a network-less
  CSP; the only channel to Stauri is a `postMessage` bridge (`call`, `getState`, `close`,
  theme, shortcuts);
- installing and updating is always a user decision, and an update that asks for new
  permissions shows the difference before it is accepted.

Two plugins ship as working examples and templates:
[**Notes**](https://github.com/magnus-redkin/stauri-dapp-notes) (a notebook kept in the
user's own log) and [**ENS**](https://github.com/magnus-redkin/stauri-dapp-ens) (`.eth`
and `.stateofus.eth` registration).

## Messages: AKK, not communities

Unlike `status.app`, Stauri's messages are **Author → Channel → Comments**, without
Communities as a user-facing concept. Each channel is backed by a technical community
with a technical `general` channel — the machinery Status uses — but the user never sees
it as a community.

Why: Stauri connects to channels it does not own, including **Telegram feeds read through
RSS**, where communities do not exist at all. A model built around communities leaves
those sources homeless; AKK treats every source as a channel and keeps them in one list.
Details: [`docs/en/akk_scheme.md`](docs/en/akk_scheme.md).

## Documentation

All documents live in [`docs/en/`](docs/en/) (mirrors in `ru/`, `zh/`, `es/`).

- [architecture](docs/en/architecture.md) — layers, data flow, the safety core, the
  network switch.
- [auth and sync](docs/en/auth_and_sync.md) — PIN, envelopes, profiles, pairing.
- [networks and balances](docs/en/networks_and_balances.md) — from the backend to a
  balance on screen, the RPC forwarder, where it breaks.
- [providers and dApps](docs/en/providers_and_dapps.md) — data sources, stores, dApp
  isolation.
- [dApp connection](docs/en/dapp-connect.md) — the EIP-1193 provider, signing, the plugin
  contract and host functions.
- [AKK scheme](docs/en/akk_scheme.md) — Author → Channel → Comments on top of `status-go`.
- [comparison](docs/en/comparison.md) — Stauri and Status: what is compared, trade-offs.
- [web3im](docs/en/web3im.md) — Web3, wallets and distributed messengers without jargon.
- [tauri-svelte vs nix-qml](docs/en/nix-qml_vs_tauri-svelte.md) — the two toolchains.
- [tests](docs/en/tests.md) — test levels, what is covered, what is checked by hand.

## What works today

- Login and profiles: PIN per profile (Argon2id → AES-GCM), profile picker, LAN pairing,
  seed phrase shown from Rust only.
- Networks: mainnet/testnet chosen before sign-in, per-network data directory, switching
  in place without a restart.
- Chat: list, search, sending, contacts and requests, channels; Telegram/RSS feeds appear
  in the same list.
- Wallet: assets with grouping and icons, send, receive with QR, swap through the router;
  buy and history are still missing.
- ENS: `.eth` and `.stateofus.eth` — the ENS plugin, which checks the name's
  availability and the price before anything is signed.
- dApp windows with the wallet: `window.ethereum`, consent per origin, message and typed
  data signing, transactions.
- Plugins: install from a repository or a manifest URL, isolated UI, theme and shortcuts
  bridged from Stauri, updates with a permission diff.
- Themes: Maroon, Light, Dark (default, in the spirit of Remix), Green, Blue; four
  languages (en/ru/zh/es); font size; update check.

## Shortcomings

- **Nix build of the libraries.** `libstatus.so` and `libsds.so` must be built in the same
  Nix environment (same glibc, same ABI); a mismatch crashes the app while loading
  `libsds.so`. `CGO_LDFLAGS`/`CGO_CFLAGS` from the shell inject host libraries and break
  the build — they must be unset.
- **A library, not a process.** A crash inside `status-go` takes the whole app down, and
  the backend cannot be updated independently of the UI. Accepted: one build pipeline
  instead of two, identical Rust on desktop, Android and Windows.
- **Relay peers before sending.** A message published before the node has Waku relay peers
  is dropped silently while the send RPC still reports success.
- **Feature gaps:** buy, history, NFTs, bridge, Keycard; plugin access to sending
  messages; an EIP-1193 provider for plugin UIs (the external dApp windows already have
  one).
- **`status-go` caches.** RPC clients are cached for the process lifetime and the balance
  cache is not invalidated — see
  [networks and balances](docs/en/networks_and_balances.md).

## Building from source

`libstatus.so` and `libsds.so` are built from vanilla upstream in Nix, then the app on
top. Full instructions: [docs/BUILDING.md](docs/BUILDING.md).

```bash
git clone https://github.com/status-im/status-go.git ~/ETH/github.status-go
cd ~/ETH/github.status-go
git checkout 5b5dca4b3            # includes #8106 (CloseAccounts)
env -u CGO_LDFLAGS -u CGO_CFLAGS -u LD_LIBRARY_PATH -u LIBRARY_PATH \
  nix develop --extra-experimental-features 'nix-command flakes' \
  --command make statusgo-shared-library

cp build/bin/libstatus.so.0 ~/ETH/stauri/stauri-app/src-tauri/binaries/libstatus.so
cp /nix/store/<hash>-nim-sds-.../lib/libsds.so \
   ~/ETH/stauri/stauri-app/src-tauri/binaries/libsds.so

cd ~/ETH/stauri/stauri-app
pnpm install && pnpm tauri dev
```

Releases are built with `scripts/release-*.sh` (AppImage, APK, NSIS installer), each step
signing what it publishes.

## Thanks

To **Claude** (Anthropic), **DeepSeek** and **Qwen** — for the code, the reviews, the
arguments about architecture, and the patience with a codebase that keeps growing.
