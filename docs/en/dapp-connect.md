# Connecting a dApp plugin to Stauri

> Draft, 2026-11-28. Nothing is implemented in Stauri yet; the process follows the Android spike and the first plugin — [stauri-dapp-market](https://github.com/magnus-redkin/stauri-dapp-market).

Complements `dapp-plugin.md`: that document holds the requirements and the threat model, this one the concrete connection process and the runtime contract. The runtime is chosen — **Extism** (on wasmtime). Sections 3–5 of the older document (a hand-written ABI) are superseded by "The contract" below.

## 1. What a dApp consists of

| Part | What it is | Who runs it |
|---|---|---|
| Module | `*.wasm`, a core WebAssembly module built from Rust/Go/Nim/C/… | Stauri in the Extism sandbox |
| UI (optional) | a static bundle: `index.html` + JS/CSS of any framework | Stauri in an isolated webview |
| Manifest | version, hash, permissions, module address, publisher signature | Stauri verifies and shows it |

Only a dApp with a manifest and a WASM module is *connected*. An ordinary application (Rust, Tauri, anything) runs as an external program: a separate window, no Stauri API.

## 2. The connection process

1. **Name.** The user enters a name (`market`, `notes.example.eth`). v1: an HTTPS registry or a GitHub Release address; v2: an ENS text record `stauri.manifest` with the manifest URL and its hash.
2. **Manifest.** Stauri downloads it and verifies the publisher signature (ed25519 over the canonical manifest JSON).
3. **Presentation.** The user sees the name and publisher (key fingerprint), version, permissions, module hash and size. Installing is an explicit action.
4. **Module download.** HTTPS; the module's SHA-256 is compared with the manifest before anything is written to disk — the same `wasm[].hash` Extism itself checks.
5. **Contract check.** Stauri reads the module's exports with `wasmparser` and compares them with `stauri.exports` (`market_list`). Source code is never read.
6. **Install.** Atomically into the data directory: `dapps/<id>/<version>/{module.wasm,ui/,manifest.json}`. Previous versions are kept for rollback.
7. **Run.** The plugin is created when its page is opened: `PluginBuilder` with limits, WASI off, `allowed_hosts` empty. The instance lives while the dApp page is open.
8. **UI.** The bundle is served from the dApp directory in a separate webview (its own origin, no Tauri IPC, no Stauri DOM); it talks to the host only through a `postMessage` bridge with an allowlist.

Updates follow the same path; new permissions need fresh consent, a publisher key change needs a separate confirmation. Uninstall removes the code and, optionally, `store.*` data.

## 3. The module contract

- Format: core WebAssembly (`wasm32`), built with an Extism PDK or by hand.
- Host functions are declared in the `extism:host/user` namespace; Market has exactly one, `http_get_json(url) -> string`.
- Exports: `#[plugin_fn]` functions (Market: `market_list`), byte input and output, usually JSON.
- Rejected at install: exports beyond the manifest, a module over the size limit, a hash mismatch, a module that fails to load in a limited test instance.
- Limits: `memory.max_pages` (Market: 256, 16 MiB), fuel per call (10⁷ in the dev host), a call timeout via `CancelHandle`, one call at a time.

## 4. Host functions

Permissions come from the manifest's `stauri.permissions` and are shown at install.
The approved list is stored in `dapps/<id>/approved.json`; host functions read
it, not the manifest on disk, so editing the manifest after install grants no
new rights.

| Function | Permission | Consent | What is reachable |
|---|---|---|---|
| `http_get_json(url)` | `http:<host>` | no | only addresses on the listed hosts; the reply is text; cache and UA live in Stauri |
| `log(msg)` | — | no | Stauri's log, tagged with the dApp |
| `store.get/set/delete` | `storage` | no | its own KV, with a quota |
| `message_targets()` | `messages` | no | contacts and community channels a message can go to |
| `message_send({chatId, communityId?, text})` | `messages` | no | send one message as the user; the picker in the plugin UI is the confirmation |
| `wallet.address` | `wallet` | no | its own subaccount address |
| `ens_quote({name, years})` | `wallet:ens-register` | no | a `.eth` name's availability, rent and registry state |
| `ens_register_request({name, years})` | `wallet:ens-register` | always (Stauri's dialog) | queue a purchase; returns its id |
| `ens_request_status({id})` | `wallet:ens-register` | no | the state of a queued purchase |

Implemented and exercised: `http_get_json` (Market), `message_targets`/`message_send` (`messages`) and the ENS functions (§13); the rest arrives as needed. Plugins have no notes functions: Notes is a core module of Stauri (§12). The plugin has no network of its own: `allowed_hosts` stays empty and every request goes through a host function, where the proxy, User-Agent, cache and limits live.

## 5. The UI bundle

- Built with any framework into static files (`index.html`, JS, CSS); Market uses Svelte 5 + Vite.
- Loaded from the dApp directory, not the network; the CSP forbids external scripts, fonts and the network; images only from explicitly allowed hosts (CoinGecko's coin images).
- Bridge: `postMessage` with `call`, `getState`, `close`; results are JSON. No `invoke()`, `window.__TAURI__` or Stauri DOM access.
- Shortcuts: a cross-origin frame sees the keyboard first, so a shortcut pressed over the plugin never reaches Stauri. The plugin forwards it as `{ protocol: 2, type: 'shortcut', name: 'close' }` (Ctrl/Cmd+Q today); the host accepts it only from the open frame and only for names it knows.
- Theme: the host sends the **token values**, not a theme name, and the plugin UI uses the same `var(--…)` as Stauri. Three paths, one contract: `?theme=<name>` in the frame URL (read by the first script, so the first paint is themed), a `postMessage` `{ protocol: 2, type: 'theme', theme, tokens }` after the frame loads and on every theme change, and `call({ function: 'theme' })` through the bridge for a UI that mounts later. Rust answers that call from a cache the application window fills whenever the theme changes, because the tokens exist only in the document's computed style.

    The plugin verifies `event.source === window.parent` and applies `tokens` to `document.documentElement.style`; it never decides which palette to use, so a theme added to Stauri reaches every plugin without a change in it.

## 6. Developing a plugin

[stauri-dapp-market](https://github.com/magnus-redkin/stauri-dapp-market) is the template:

```
plugin/      Rust + extism-pdk: market_list() -> JSON
ui/          Svelte 5 + Vite: one page
dev-host/    the same host Stauri uses: sandbox, http_get_json, /api/market
manifest.json
scripts/build.sh
```

`cargo run --release -- --once` in `dev-host/` prints exactly what Stauri receives from the plugin; without the flag it serves `http://127.0.0.1:8099` with the UI and `/api/market`. The plugin and its interface are tested before they exist in Stauri, against a host that matches the real one.

Install hash: `scripts/build.sh` builds the module and writes its SHA-256 into `manifest.json`; release v0.1.0 carries that artifact, and the hash in the manifest and in the release match.

## 7. Market as a plugin

The built-in Market section is gone: once the plugin proved the mechanism, `market.rs`, `fetch_market_data` and `MarketMain.svelte` were deleted, and the icon disappeared from the navigation. Market installs from its repository like any other plugin. Stauri keeps Chat and Wallet as sections of its own; the rest arrives as plugins.

## 8. Security — what is checked and what is guaranteed

- Manifest signature + module SHA-256: MITM and file substitution are closed.
- Sandbox: no WASI, no network, no files; only declared host functions; fuel, memory and time are bounded.
- UI: isolated origin, network-less CSP, allowlisted bridge.
- Money and messages: outside the plugin's reach; later through host functions with consent.
- Audit log: installs, updates, host-function calls, limit stops.

Not guaranteed: that the dApp is useful, that its UI is honest within its pane, that the publisher is well-intentioned; nor that Stauri, the webview or wasmtime are free of bugs.

## 9. Android

The spike confirmed it: Extism 1.41 runs on `aarch64-linux-android` — the host was built with the NDK, and the plugin ran on the device both from the shell and in the app domain (`run-as`). Requirements: rustc ≥ 1.96 for extism 1.41 (Stauri is on 1.94 — bump the toolchain on integration), the NDK linker and `CC_aarch64_linux_android`. Costs: size (the unstripped host with wasmtime is ≈ 26 MB; a stripped application build is smaller), and Android is Tier 3 for wasmtime — keep a device smoke test in CI.

## 10. Open questions

1. Manifest signature format and JSON canonicalisation (one Rust implementation for the host and for `scripts/`).
2. The name registry: HTTPS in v1, ENS in v2; who holds publisher keys and how they are revoked.
3. The UI bridge API: a fixed minimum (`call`, `getState`) or derived from `stauri.exports`.
4. `http:*` permissions: per-dApp host lists; whether to show concrete addresses to the user.
5. Lifecycle: one window/page per dApp; background calls are deferred.
6. A module signature separate from the manifest (Extism checks `hash`; a signature is ours).

## 11. What is implemented (0.5.6-dev)

- The dApps section: a "dApp manifest URL" field, install, the installed list with versions, Open and Remove.
- Install: manifest over HTTPS → SHA-256 check of the module and `ui.tar.gz` → extraction that refuses absolute paths and `..` → atomic write to `dapps/<id>/<version>/` with a `current` pointer.
- Run: Extism, WASI off, `allowed_hosts` empty, the memory cap from the manifest (256 pages by default), fuel per call, and host functions the manifest asks for: `http_get_json` (limited to the hosts in the `http:<host>` permissions, 60-second cache), `message_targets`/`message_send` (`messages`) and the ENS functions (§13). Plugins no longer have notes functions (`notes_list`, `notes_put`, `notes_remove`, `note_export`) — Notes is a core module.
- Module language is the author's choice. Market is Rust; the ENS plugin is Nim compiled to `wasm32` with a hand-written Extism ABI shim — the same contract, a different toolchain. The Notes plugin (`magnus-redkin/stauri-dapp-notes`) is retired: Notes is a core module of Stauri.
- UI: served by a loopback server on a random port with a per-session token in the path, a network-less CSP; the bridge is `POST api/call` with `{function, input}`.
- Address: a manifest URL, or a GitHub repository — `https://github.com/owner/repo`, its `releases/latest` page, or a link to a release asset. All of them resolve to `manifest.json` at the repository root, which the release pipeline updates, so the install link stays short and stable.
- Updates: the address a plugin was installed from is recorded next to it. `dapp_check_updates` reads that address, compares versions and reports the new version and its permissions; `dapp_update` fetches the manifest again and checks it against what the user confirmed (version and the full permission list), then stages the new module, checks that it instantiates, switches `current` and deletes the previous version immediately. A manifest that changed between the check and the install is refused. Installing a dApp whose id is already taken from another source is refused.
- ENS: `wallet:ens-register` and `ens_quote`, `ens_register_request`, `ens_request_status`. The request queue and the confirmation dialog (account, price, password) live in the application; commit and register in `ens_eth.rs`. The plugin is `magnus-redkin/stauri-dapp-ens`, written in Nim (§13).
- Extism needs rustc 1.96: the project pins it in `rust-toolchain.toml`.

Not yet: an ed25519 manifest signature, a name registry and ENS, dApp windows on Android (desktop only for now), consent prompts for future "dangerous" host functions.

## 12. The Notes record format (v2)

A note is never stored as an object that gets edited. It is a projection of an
append-only log, and every change is a new record:

```json
{"v":2,"op":"add","id":"n1","title":"…","body":"…","lamport":7,"device":"9f3a…","ts":1795899343000,"tags":["work"],"color":"blue"}
```

- `op` — `add`, `update` or `delete` (a tombstone);
- `id` — generated by the client and stable across edits;
- `lamport` — logical clock: greater wins; a tie is decided by `device`;
- `device` — the installation id, kept in the data directory;
- `ts` — wall clock, for display and sorting only, never for merging;
- `tags` — free-form tags, trimmed and de-duplicated by the host;
- `color` — a palette label (`red`, `orange`, `yellow`, `green`, `blue`,
  `purple`) or empty; anything else from a plugin is dropped.

Version 1 records are a prefix of version 2 (the organisation fields are simply
absent), so a log written before them still merges.

Merge: for each `id` the record with the greatest `(lamport, device)` wins. The
rule is total and order-independent, so every device converges to one state.
Records with an unknown version or an unknown `op` are ignored rather than
"applied just in case". A deleted note stays in the log as a tombstone and cannot
be brought back by an older record.

Storage: `<data>/notes/<network>/<keyUid>/log.json`, `…/outbox.json` (records not
yet accepted by the channel) and `device`, the installation id. Every profile and
network has its own directory; the old shared `<data>/notes` is not read.

Transport: a personal public chat whose topic is `sha256(public key)`, one pointer
message `notes-community:0x…` in it, and the records themselves in that community's
`general` channel, which status-go encrypts and the store nodes keep for a late
device. This is a core module (`src-tauri/src/notes_sync.rs`): `notes_put`/
`notes_remove` write the record to the outbox before returning, and a flush sends
whatever is queued, oldest first, forgetting each record only once the channel
accepted it. A failed send is retried on the next write, refresh or live signal;
the merge rule absorbs a repeat. There is no synchronisation procedure for the
user: on opening the Notes section the module flushes the outbox, asks the
mailserver for history and reads every page of the channel by cursor; a
`messages.new` signal for the notes chats triggers an early pull. Commands —
`notes_list`, `notes_put`, `notes_remove`, `notes_refresh`,
`notes_transport_command`, event `notes-changed`; the interface reloads the list
on it. Both halves are proven by the `tests/integration/notes_*.sh` spikes.

## 13. The ENS plugin: the wallet behind host functions

`.eth` registration is the first case where a dApp needs the wallet, and it sets the
shape every money-facing plugin will have. The reference implementation is
[`magnus-redkin/stauri-dapp-ens`](https://github.com/magnus-redkin/stauri-dapp-ens),
written in Nim.

### The language is not the cost

A plugin never signs and never sees a key: it sends JSON to host functions and reads
JSON back. The wallet work — quote, commitment, calldata, password, both transactions
— lives in `src-tauri/src/ens_eth.rs` and `ens_queue.rs` and is shared with Stauri's
own screens. That is why the Nim plugin costs no more than a Rust one would: the host
side is the work, and it is the same for any language. The module-side surface is
three string functions, which the Nim ABI shim already covers.

### Why the request is asynchronous

Host functions run inside a plugin call, synchronously. Waiting there for a password —
a minute or more, in a dialog the user may never open — would burn fuel, trip the call
timeout and pin the instance. So the plugin only queues the intent; Stauri shows its
own dialog with the account, the price and a password field; the plugin polls the
status:

`awaiting → committing → waiting → registering → done` (with the transaction), or
`failed` with the reason, or `cancelled`.

The password and the transaction do not cross into the sandbox, and the plugin cannot
change the account, the value or the destination: the calldata is built next to the
signing code.

### The `.eth` path

Reads go through the local RPC forwarder (`eth_call`): status-go's ENS service covers
`.stateofus.eth` only (`ens_ownerOf`, `ens_expireAt`, `ens_addressOf`) and knows
nothing about `available` or `rentPrice`.

Two transactions from `ETHRegistrarController` v3 on mainnet:

1. `commit(commitment)` — gas only. The secret is kept in
   `<data>/ens/<chain>-<label>.json` (0600), so an interrupted purchase resumes
   without a second commit and a second wait.
2. after `minCommitmentAge`, `register(...)` with the rent as value. Availability and
   price are read again immediately before sending; a name taken meanwhile and a price
   above the one approved in the dialog stop the transaction before it costs gas.

Both transactions are confirmed by a receipt (`eth_getTransactionReceipt` through the
RPC forwarder, up to 300 s): `waiting` until commit is `Confirmed`, then the commitment
age is read from the controller (`commitment_age`), not from the local clock; `done` is
set only after register is `Confirmed`, while `Reverted` and a timeout become `failed`
with the reason. The commit secret is removed after a confirmed register. For
`.stateofus.eth` the profile row and the contact update also follow a confirmed receipt.

Every status-go call in the ENS path (`ens_*`, `wallet_*`, `settings_getSettings`,
`accounts_getAccounts`) is bounded by a 60 s timeout (`Backend::call_with_timeout`), and
forwarder reads by 20 s, so a request cannot hang forever: with a stuck backend or RPC it
turns into `failed`. With no forwarder running the receipt wait fails at once instead of
polling for 300 s.

The quote reports `controller_ok`: when BaseRegistrar does not authorize the controller,
`register()` reverts inside the contract for every client. The dialog shows it as a
warning and the plugin blocks the button; it is nobody's wallet problem.

### Limits

- Mainnet only: the addresses are constants, and `.eth` names do not move between
  networks.
- Labels follow the purchase script: 3–63 lowercase latin letters, digits or hyphens,
  no leading or trailing hyphen.
- `.stateofus.eth` is part of the same screen now: the domain is chosen in the
  plugin, and the host registers the name through the Status registrar — paid in
  SNT through the wallet router, for a year at a time. The plugin's quote can
  answer ownership only (the router's price needs the paying account, and reads
  it in Stauri's dialog); after the transaction the name is recorded in the
  profile and pushed to contacts.
- Renewals, records and name management are not implemented yet.

## 14. The wallet in a dApp window (EIP-1193)

A dApp opened from the Home list runs in its own window with `window.ethereum`
injected before the page's scripts. It is not a plugin and needs no manifest: the
page talks to the wallet the way MetaMask taught it to, and Stauri answers, not
the page.

| Method | What happens |
|---|---|
| `eth_chainId`, `net_version` | the active network, without a prompt |
| `eth_accounts` | the account granted to this origin; `[]` before a connection |
| `eth_requestAccounts`, `wallet_requestPermissions` | the dialog, every time; it shows the account already granted and offers another |
| `wallet_switchEthereumChain` | the active chain only; another one is refused with code `4902`, because switching means a logout and a backend restart |
| `eth_getBalance`, `eth_call`, `eth_getCode`, `eth_getBlockByNumber`, `eth_estimateGas`, `eth_gasPrice`, `eth_blockNumber`, … | forwarded to the chain through the application's RPC forwarder |
| `personal_sign` | the dialog shows the text, then the profile password; the page gets the EIP-191 signature |
| `eth_sendTransaction` | the dialog shows recipient, amount, fee and calldata, then the password; the transaction is built, signed and sent by Stauri |
| anything else | JSON-RPC error `4200` — the page sees a refusal, not a hang |

What the page never receives: the password, a way to sign bytes of its choosing
without the dialog, or the seed phrase. The account it gets is the one the user
granted for that origin; a request naming another address is refused with
`4100`. A decline is `4001`.

Two details are the wallet's own, not the page's: the password is asked for every
signature, and a transaction's nonce, gas and gas price come from the node while
the transaction is built for the dialog — so the fee shown is the fee charged.

`personal_sign` accepts both parameter orders (`[data, address]` as EIP-1193
defines and the `[address, data]` some older clients send) and plain text as well
as hex. The signatures are EIP-191 version 0x45 — the same bytes every wallet
signs for the same text.

`eth_signTypedData_v4` signs a structure, not a text: the dialog lists the domain
(name, version, chain, contract) and every field of the declared `primaryType`,
nested structures indented, and warns when the structure names a network other
than the active one. The summary is built from the structure and the types, never
from prose the page supplies — a wallet that prints the dApp's own sentence can be
talked into any sentence. The JSON is handed to `wallet_signTypedDataV4` exactly
as received, so what the user approved and what is hashed are one input.
