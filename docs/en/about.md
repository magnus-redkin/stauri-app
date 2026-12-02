## What is Web3 IM?

A messenger where messages travel through a peer-to-peer network instead of a company's server. Nobody holds the whole history, and nobody can delete or read it on the way.

The wallet lives in the same app, because the identity behind the messages is the same key that holds the money. There is no account on a server: the key pair *is* the account.

[Full document](web3im.md)
[Status](https://status.im)

## What is the Status network?

Status is a set of open programs — the Status app, the `status-go` engine and the Waku transport — that together form one network. Nodes find each other through a boot list and exchange sealed messages; the messenger and the wallet travel over the same network.

Stauri builds the same engine as Status — the official `status-go` — unmodified. The engine reads the list of profiles once at start and keeps it in memory; Stauri needed to read another network's list without restarting the application, so it added one function that closes that list.

That change was contributed upstream and accepted in [status-im/status-go#8106](https://github.com/status-im/status-go/pull/8106): two files, about forty lines, no cryptography and no keys — the list it closes holds profile names and settings, not secrets. The fork and the local patch are gone; Stauri builds vanilla `status-go`.

Without it, switching networks would ask to restart the application.

[Architecture](architecture.md)

## How do I get an ENS name?

ENS is a human-readable name for an address: instead of a long string of characters people see `yourname.eth` and can pay to it.

Registration of `<name>.stateofus.eth` with the Status registrar: the fee is paid in STT (Sepolia) / SNT (mainnet), and gas in ETH of the same network.

Install the ENS plugin: Stauri → dApps → Examples, click ENS, then "install plugin". Or paste the address: https://github.com/magnus-redkin/stauri-dapp-ens

What your wallet needs:

| What | How much | Why |
|---|---|---|
| SNT (ERC-20 on Ethereum) | ≥ 10 SNT | the deposit for the name, goes to the registrar |
| ETH (EVM) | ≥ 0.001 ETH | gas; at today's prices 0.0001 is enough |

The 10 SNT (about 6 cents) comes back after a year.

Three ways to get SNT:

1. Withdraw from an exchange. Buy SNT and withdraw it over Ethereum (ERC-20) to the address from Wallet/Receive. Note: "SNT" also exists on other networks (BNB Chain) — you need Ethereum mainnet.
2. Swap inside the app. If you have ETH, open the Swap tab (mainnet only): ETH → SNT.
3. A transfer from a friend — 10 SNT plus gas for them.

Three confirmations of the prompts — and the name is yours.

Why does buying SNT need ETH, when USDT alone is not enough?

A Telegram wallet, for instance, can swap USDT to ETH without having ETH, while Status, built on Ethereum, cannot. The explanation is simple: a Telegram wallet is custodial, the swap happens in its internal ledger with no blockchain involved — so no gas. Stauri is non-custodial: the keys are yours, every operation is a real Ethereum transaction, and the network charges gas. That is the price of control: nobody can freeze or cancel your transaction, and nobody can pay for it either.

A `.eth` name — in the same plugin choose the name type: `.eth`, if free, costs about $5. (At the time of writing unavailable due to some registrar glitches.)

[ENS](https://ens.domains)

## How do I sync devices?

Syncing moves a profile — with its keys and history — from one device to another. Both devices must be on the same local network, for example the same Wi-Fi.

1. On the device that already has the profile, open **Profile** and press **"Code for sync"**. Stauri shows a short numeric code and waits — leave that window open.
2. On the second device, on the entry screen choose **"Restore or sync"**, then **"Sync from another device"**.
3. Type the code from the first device.
4. Wait for the confirmation: the profile appears in the profile list, and you sign in with the same PIN or password as on the old device.

The code is one-time and lives for a few minutes: if it expires, press "Code for sync" again. If the devices do not see each other, check that they are in the same subnet and that the first device is not on a Wi-Fi guest network.

[Auth and sync](auth_and_sync.md)

## Download

The latest version is on the releases page. It carries the AppImage for Linux, the APK for Android and the installer for Windows.

![QR code](/docs/stauri_qr.png)

Point a phone camera at the code and the same page opens.

[Download the latest version](https://github.com/magnus-redkin/stauri-app/releases/latest)

## TODO / DONE

What works today, and what is next. The list is short on purpose: only what shapes the product.

**DONE**

- Profile: create, PIN, log in, seed phrase, display name.
- Chats, channels, contacts, comments.
- Wallet: assets, send, receive, swap; ENS name.
- Market, Notes and ENS as plugins; external feeds; dApps in separate windows with
  `window.ethereum`, signing and transactions.
- Five themes, four languages.
- Android and Windows builds; network switching without restart.

**TODO**

- iOS and macOS builds.
- Renewing names and setting records from the ENS plugin.
- Buying crypto for fiat (a placeholder now).
- Plugin access to sending messages, and an EIP-1193 provider inside plugin UIs.
- Transaction history, NFTs, bridge.
- Transaction history, NFTs, bridge.
- Keycard, push notifications.

[Plans and architecture](architecture.md)
