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

## How do I get an ENS name?

ENS is a human-readable name for an address: instead of a long string of characters, people see `yourname.eth` and can send to it.

In Stauri: open Profile, choose the ENS name, check whether it is free, look at the price, and confirm. The name is registered in the Status subdomain (`yourname.stateofus.eth`) and belongs to your address. It costs a yearly fee in ETH plus network commission.

A name is not a username: it does not help anyone find you in the messenger, it makes payments to you easier.

[ENS](https://ens.domains)

## How do I sync devices?

Syncing moves a profile — with its keys and history — from one device to another. Both devices must be on the same local network, for example the same Wi-Fi.

On the device that already has the profile, open Profile and take the **Code for sync**. On the empty device choose "Restore or sync", enter that code, and the profile arrives. The code lives for a few minutes and cannot be reused.

[Auth and sync](auth_and_sync.md)

## TODO / DONE

What works today, and what is next. The list is short on purpose: only what shapes the product.

**DONE**

- Profile: create, PIN, log in, seed phrase, display name.
- Chats, channels, contacts, comments.
- Wallet: assets, send, receive, swap; ENS name.
- Market as a plugin, external feeds, dApps in separate windows.
- Four themes, four languages.
- Android build; network switching without restart.

**TODO**

- Windows build.
- `.eth` names in Stauri: register, renew and set records without a dApp
  browser. Plan and stages: [`.eth` names](ens_eth.md).
- Buying crypto for fiat (a placeholder now).
- `window.ethereum` inside dApp windows.
- Transaction history, NFTs, bridge.
- Keycard, push notifications.

[Plans and architecture](architecture.md)
