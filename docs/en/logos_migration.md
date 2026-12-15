# The Plan for Moving to Logos

This document records how Stauri leaves `status-go` behind and moves to Logos,
and it is the place where notes on the test applications accumulate: each one
lives in its own GitHub repository, and whatever it turns up is carried over
here rather than left in a chat.

Companion documents: `architecture.md` (layers and boundaries),
`akk_scheme.md` (the Author → Channel → Comments scheme),
`status_outdated_architecture.md` (why `status-go` is built the way it is),
`tests.md` (test levels).

---

## 1. The principle: follow the Logos developers

The decision goes to compatibility with how Logos is built by its own
developers, not to a simpler scheme of our own. What follows from it is the
main point: **communities stay**. They exist in Logos, so Stauri neither
invents nor bypasses them:

- a channel from the Status network is a channel inside a community, as before;
- a Stauri channel that needs a community only as a technical wrapper (topic,
  key, membership) gets such a community hidden from the user;
- flat channels without a community above them (RSS and other sources) keep
  living without one.

The alternative—our own message envelope and our own topics—was rejected: it
would mean less code now, but it would cut the app off from Status users and
from their changes, and the divergences would have to be chased by hand.

Consequences to keep in mind:

- the hidden community is visible to every other Status client; "invisible"
  applies to Stauri's interface only, so the wrapper needs a meaningful name;
- key granularity equals membership granularity: one wrapper for all channels
  means one audience for all channels;
- a community's identifier is the control node's public key, so the wrapper's
  key must either be derived deterministically or go into the profile backup,
  otherwise the channel becomes a different channel after a reinstall;
- "promoting" a technical wrapper to a real community changes the ID and the
  topics, that is, it is a new address for the channel; history is not promised
  to survive it.

## 2. The seam: an adapter behind a process boundary

Logos modules are shared libraries with a C interface (`libwaku` for
`nim-waku`) that the Logos Core host loads into itself. In Stauri they must not
reach the interface process or, worse, Rust through FFI:

- the adapter is a separate process talking JSON-RPC over a socket or stdio,
  the way `status-go` spoke as a sidecar before it became a library;
- a crash in Nim does not take the window with it;
- the same binary runs in the console and as a Tauri sidecar, so "a console
  application first, the real one later" does not require a second
  implementation;
- in tests the adapter is replaced by a fake.

While the Logos Core ABI is still moving, take the library directly
(`libwaku`) and add the Core wrapper later: the C interface surface is the
more stable one.

## 3. A differential bench instead of demos

The value of the test applications is not that "we saw it work" but that their
behaviour can be compared with the current one. To that end Rust gets a
`MessagingBackend` trait (channel, publish, subscribe, history, members) with
two implementations: `status-go` and Logos. Scenarios are written once and run
against both:

- create a channel, publish a message, receive it in a second instance;
- restart the process and catch up on history;
- leave a channel and check that the key changed;
- join a channel from the Status network and reply in it.

Switching in the end is a change of the trait's implementation, not a rewrite.

## 4. The order of work

1. **Message delivery** (`libwaku`): topics, publishing, subscribing, keys,
   offline catch-up. This is the closest analogue of what `status-go` does
   today, and all the mechanics are exercised on it.
2. **Communities and channels**: membership, keys, rotation, the hidden
   channel wrapper.
3. **History and storage** (Codex, if it is actually needed): a local store and
   a mailserver-like catch-up are enough for channels.
4. **The wallet** last and as a separate adapter: it depends on Nomos and is
   the riskiest part. Reading first (balances, history), signing after.

## 5. Building and pinning

The modules are research-grade and revisions move often. Build the `.so` with a
script modelled on `sync-android-native.sh`, pin exact commits and keep the
build next to the project rather than "the latest from the branch": otherwise
"it worked yesterday" becomes the norm.

## 6. The test applications

Each one is a separate GitHub repository. This is also where the notes on it
accumulate: what was confirmed, what broke, what had to be worked around.

### 6.1. `logos-delivery` — message delivery

- **Repository:** *(not created)*
- **What it checks:** publishing and receiving by topic, two processes on one
  machine, keys, behaviour without peers, offline catch-up after a restart.
- **Notes:** *(empty so far)*

### 6.2. Communities and channels

- **Repository:** *(not created)*
- **What it checks:** creating a community and a channel, membership, key
  rotation, joining a channel from the Status network, the hidden wrapper of a
  Stauri channel.
- **Notes:** *(empty so far)*

### 6.3. The wallet and Nomos

- **Repository:** *(not created)*
- **What it checks:** reading balances and history, then signing; separately,
  what of that is available at all without running a node.
- **Notes:** *(empty so far)*

### 6.4. Storage (Codex)

- **Repository:** *(not created)*
- **What it checks:** whether channels need it at all; if they do, the cost of
  storing history and catching up.
- **Notes:** *(empty so far)*
