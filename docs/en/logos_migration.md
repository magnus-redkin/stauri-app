# The Plan for Moving to Logos — chat-first

This document is the working plan and journal for moving Stauri from
`status-go` to Logos. It is written in plain, conversational language, the way
the discussion went, with technical inserts: it matters to keep not only "what
we are doing" but also "why we decided exactly this". Notes from the test
applications are appended here rather than left in chat.

Companion documents: `architecture.md` (layers and boundaries),
`akk_scheme.md` (the Author → Channel → Comments scheme),
`status_outdated_architecture.md` (why `status-go` is built the way it is),
`tests.md` (test levels).

---

## 1. Why chat-first, and what a community really is in Waku

The discussion started with why Status uses the
"community → channel → message" scheme. Short answer: **a community is not a
way to generate a Waku topic**. A Waku topic is just a routing key, an
arbitrary string; in Status a public chat derives it from its name and a 1:1
chat from the shared secret of the pair of keys. A community is not needed for
a topic.

What a community is actually for:

- **the encryption key.** Waku is a public broadcast network: anyone can
  subscribe to any topic, and topic names are not secret. What protects
  messages is not the topic but the community's symmetric key, handed to
  members encrypted to their personal keys and rotated when membership
  changes;
- **membership and rights.** The member list, roles, token-gating, invites;
- **identity.** The community ID is the control node's public key, which signs
  changes to metadata, rights and the channel list;
- **structure.** One community aggregates channels and gives them one key;
- **history.** Control nodes and mailservers store history per community.

Traffic is saved by subscribing to content topics: a node subscribes only to
the channels it needs, and other messages do not reach it. The unit of
filtering is **the channel**, not the community. The community is a layer
above channels with a key, membership and rights.

### What changed with Logos Basecamp/Chat

In `logos-chat-module` (Logos Basecamp Chat) the model is **chat-first**: the
primary entity is a chat, and a community is a secondary aggregation, "a group
of group chats". A chat can exist outside a community, one chat can belong to
several communities (M:N), and a community is not a container of content and,
unless the module gives it a separate key, is not a cryptographic boundary
either.

| Aspect | status-go (community-first) | logos-chat-module (chat-first) |
|---|---|---|
| Primary unit | community | chat |
| Chat outside a community | impossible | normal |
| Chat ↔ community | 1:N, rigid | M:N, loose |
| Role of a community | container and control | aggregator and discovery |
| Crypto boundary | community | chat (within the module's abilities) |

**Stauri's decision:** follow the Logos developers instead of building a
simpler scheme of our own. That means using `logos-chat-module` (a wrapper over
`libchat`) and the chat-first model, organising communities as groups of chats.
Old channels from the Status network must keep working through the existing
`status-go` adapter; a hidden technical community for them is a detail of that
adapter, not of the domain model.

### Four message formats

Stauri has four message formats: flat RSS, Status, Logos and Stauri. The
primary one is **Logos**: RSS and Status are converted into it on input, and
from there on every part of the code works only with the Logos model.

| Format | What it is | How we handle it |
|---|---|---|
| RSS / flat | feed items: title, link, author, date | converted into a Logos message; read-only in the first stage |
| Status | status-go fields: `text`, `responseTo`, attachments, edits, deletions, requests | converted into the Logos model by a separate status-go adapter |
| Logos | `content` (a string), `sender`, `timestamp_ms`, `message_id`, `delivered`, `from_self` | the primary internal and wire format |
| Stauri | extended Logos: roles, mandatory labels, log | special channels only, later; through a protocol/module extension or control messages |

Converting Status and RSS into Logos normalises the internal representation;
it does not re-encode old traffic on the network. The old transport stays
`status-go` (received by a separate adapter), the new one is Logos
(`/logos-chat/1/...`, `DirectV1`, `GroupV3`, its own account registry and
encryption). "Understanding the format" means picking the backend/source at
the adapter boundary, not guessing the format from bytes in one stream.

Since the Logos model is poorer than Status, we use the "superset" approach:
the base message fields are as in Logos, while attachments, edits, deletions,
requests and other Status fields are handled in the UI/adapter and, when
needed, encoded into the text. For RSS the title, link, author and date are
likewise put into `content`; in the first stage RSS stays one-way. Two-way
TG/Discord/WhatsApp through plugins is a separate task later.

The full Stauri format (roles, labels, log) is only for special channels, is
switched on by an explicit request, and only after ordinary channels/groups
work completely. It can be carried either by an extension of the Logos
module/protocol (needs a PR) or by separate control messages/a dialogue in the
chat. By default all exchange is plain Logos text; unknown messages are logged
and do not break reception.

## 2. Stauri's domain model: the channel first

- **The channel is the primary entity.** In Logos it is a group
  (`kind: "group"`): the module has no separate "channel" type, and none is
  needed. A Logos group is a channel. One channel can belong to several
  communities (M:N).
- **A 1:1 chat is a channel too**, just with `kind: "direct"`. It is a special
  UI case of a 1:1 channel; on the transport it is created with
  `create_conversation`.
- **A community is a group of channels.** It is not a content container and
  not a cryptographic boundary. In the first stage the list of communities and
  their contents is stored locally/in the UI; a channel may belong to several
  communities.
- **Everything as in Logos/Basecamp Chat.** A Stauri user must see what a
  Basecamp Chat user sees: the conversation list, `New chat` → direct/group, a
  group with a name and description (Logos does not allow changing them after
  creation), the member roster, invitation by address, messages with their
  sender and delivery status. Creating a channel and changing its metadata
  follow the Logos rules; no roles or rights of our own in the first stage.
- **The message model is the Logos one:** `content`, `sender`, `timestamp_ms`,
  `message_id`, `delivered`, `from_self`. Extension by "superset": Status
  fields (attachments, `responseTo`, edits, deletions, requests) and RSS fields
  (title, link, author, date) are handled in the UI/adapter or encoded into
  `content`; a plain Logos message goes onto the Logos network.
- **Legacy status-go is a separate adapter in a separate module.** A Status
  community → a community as a grouping of channels, a Status channel → a
  channel (Logos group), 1:1 → direct. The hidden technical Status community
  stays inside the adapter. Old chats and channels keep working, and their
  data is normalised into the domain model when read. Real network migration
  of old chats into Logos groups is not done in the first stage: it is not a
  simplification of the format but a transfer of identity, keys, membership
  and history between incompatible networks. If needed, it will be a separate
  import/export later. The adaptation lives in one module so it can be
  replaced without touching the rest of the code.
- **RSS and other flat sources** are converted into a read channel (Logos
  messages) without a community; in the first stage they are read-only.

## 3. Roles and mandatory access control (later)

The full Stauri mode (roles, mandatory labels, log) is only for separate
special channels and only after ordinary channels/groups work completely. It
cannot be switched on in an ordinary Logos channel: it will need separate
control messages/a dialogue that move the exchange into special mode, or a
refusal, "this is a special channel, sorry". How extensions are carried—a PR
to the Logos protobuf/contract or control messages—will be decided later. What
follows is a preliminary design; it is not part of the first stage.

### Roles—the first plugin

A role is a named set of capabilities assigned to a member in a chat or
community. Roles are customisable, one member may hold several, inheritance and
expiry are possible. Assignment and revocation are assertions signed by the
owner/admin and published in the chat's control log: free, fast and requiring
no blockchain.

**Token-gated** access is only an optional condition later, not the basis of
roles. Status has token-gated communities (ERC-20/721/1155), but ready-made
"role tokens" in the chat module cannot be assumed; moreover a public token
reveals who holds which role and drags in a dependency on a wallet and the
network. A token-ownership check can become a separate condition for granting a
role when needed.

A role must not grant a right to bypass a mandatory label: roles may only
widen access within what is allowed.

### Bell–LaPadula and explicit declassification—the second plugin

Levels: `PUBLIC` (for everyone), `CONFIDENTIAL` (official use), `SECRET`
(secret), `TOP_SECRET` (top secret); "need to know" categories can be added
later. The classical rules:

- **No read up:** a member can read a chat only if their clearance is not below
  the chat's classification;
- **No write down:** by default a member with clearance above the chat's
  classification cannot write to it.

A classification label is put on the chat (for a start), and clearance on the
member's membership in the chat or community, not on the global profile:
otherwise it is unclear who granted it and why it applies in every chat.
Initially clearance is granted by the owner/admin with a signed assertion; an
external issuing authority is a possible extension later.

**Explicit declassification:** when posting to a chat whose label is below the
author's clearance, sending is blocked until the "Рассекречиваю сообщение"
("I declassify this message") checkbox is ticked. The message is published
with the chat's label, and a signed record goes into the shared log: who, when,
to which chat, the message hash, from which level to which.

**The shared log** is the chat's (or community's) control log, append-only:
entries are signed by their author and hash-chained, so they cannot be
rewritten after the fact. Role and clearance grants and revocations go there
too. Ordering can follow the module's message sequence; no separate consensus
is built. One nuance: a declassification record reveals the author's clearance
level to everyone who reads the log; we must consciously decide whether to
write the exact level or only the fact "declassified from a higher level".

**The cryptographic boundary.** A plugin can forbid display and sending, but
if the chat's decryption key sits in the core and is available to every
member, real protection rests on policy alone. Real separation by level
requires keys split by classification and rotated when clearance changes. That
is a requirement for the future module/core and must be kept in mind when
designing the format.

## 4. What special mode will need (later)

This is not part of the first stage. It will be needed when we get to special
channels. Plugins must not merely draw badges; they must make decisions the
core is obliged to enforce. So when special mode is switched on, the base layer
needs extension points that by default allow everything:

- **policy port**—`canRead`, `canWrite`, `canAssignRole`, `canSetClearance`,
  `canDeclassify`; the core asks it before displaying, sending and changing
  membership;
- **domain events**—message created/deleted, member added/removed, metadata
  changed; a plugin subscribes to them;
- **plugin storage**—roles and labels must survive a restart;
- **fields the core stores but does not interpret**: chat/message label (none
  by default), declassification record, role grants, clearance in membership.
  Without them the BPL plugin cannot attach anything to a message.

## 5. Stages of work

1. **Research** of `logos-chat-module`/`libchat`: API, transport, format,
   storage, Basecamp resource use. Done; results below.
2. **First stage—1:1 chats and Channels in both formats, transparent to the
   user** (once this plan is fixed). The goal: 1:1 chats and channels work in
   the old Status format and in the new Logos format; the adapter chooses the
   format and the user does not see it. New chats and channels are created in
   Logos, old Status ones keep working through the previous adapter;
   `status-go` stays in parallel. The core modules are **Messaging**,
   **Notes**, **Wallet**:
   - **Messaging—domain model and two adapters:** `src-tauri/src/chat/` with
     `Channel`/`Message` (channel = Logos group / Status channel, 1:1 =
     direct); the `chat/status.rs` adapter normalises `wakuext_*` into the
     model without changing behaviour; the `chat/logos.rs` adapter runs on the
     embedded `logos-chat` (`logos_chat::open`, `direct`/`group`, roster,
     sending, delivery, events, `history_only` honestly read-only, its own
     storage in `app.db`, `data_dir`, `DbKey` from the profile); the adapter
     is chosen per conversation, not by the user. **Messaging has no roles, no
     BPL labels and no special mode**: they stay separate plugins later
     (items 6–7) if ever needed. The Rust probe and measurements (see §6) are
     done; results are in §7.1;
   - **transparent UX:** one list of Status and Logos conversations; 1:1 and
     channels are created in Logos; opening, reading, sending, the roster,
     invitations and `history_only` go through the conversation's adapter;
     Status fields (attachments, replies, edits) appear as a "superset" in the
     UI/text; Status communities stay a grouping of channels as before;
   - **Notes—a permanent core module of Stauri** (see §7.6), alongside
     Messaging and Wallet rather than a plugin: notes are read in their current
     state from any device (desktop and phone) without a synchronisation
     procedure;
   - **cross-building for mobile**: `liblogosdelivery` and the Rust part for
     Android `arm64-v8a` with a run on a device, then iOS
     (`aarch64-apple-ios`) on a GitHub Actions macOS runner (see §8); check RLN
     on mobile; the memory target is tens, not hundreds, of MB on a phone;
     `Core` by default, `Edge` after the sending fix lands upstream;
   - **tests:** unit/component tests for Status/Logos normalisation, the domain
     model and notes merge; integration through the adapter and
     `stauri-logos-chat`; agent-desktop Stauri ↔ Logos Basecamp/Chat for 1:1, a
     group/channel and Notes on two instances; interop with Status Desktop must
     not break; isolated profiles and directories.
3. **Second stage—two-way external networks**: TG/Discord/WhatsApp through
   separate plugins on top of the working groups/channels mechanism; RSS stays
   one-way. A separate task.
4. **Stauri special mode** (after channels and the Logos decision): control
   messages/a dialogue to move a channel into special mode, or a refusal;
   special channels only; a protocol/module extension through a PR or control
   messages.
5. **Extension points in the core** (for special mode): policy port, events,
   plugin storage, label and log fields; everything allowed by default.
6. **The Roles plugin** (not part of the Messaging module; a separate plugin
   later, if ever needed): custom roles, grants, revocations, log; token-gated
   as an optional condition later.
7. **The BPL plugin** (not part of the Messaging module; a separate plugin
   later, if ever needed): chat labels, clearance in membership, explicit
   declassification with the checkbox, shared signed log; then key separation
   by level when the transport supports it.
8. **`status-go` stays for now:** it runs in parallel with the Logos module;
   new chats and channels go to Logos, old ones through the Status adapter.
   The wallet is a separate adapter and later.

## 6. Research on logos-chat-module: what was found

At the time of research `logos-co/logos-chat-module` is a module **in Rust**,
not Nim. It wraps `logos-messaging/logos-chat` (libchat) and exposes a LIDL
contract (`rust-lib/chat_module.lidl`); it is loaded as a `cdylib` by the
`liblogos_core`/`logoscore` host. In `metadata.json` the module version is
0.4.1; the `logos-chat` revision in `rust-lib/Cargo.toml` is
`25f062ab564a81684315aabdde09dd80be50bc0d`.

The module depends on `delivery_module` (Logos delivery) and its RLN chain
(`rln_module`, `rln_lez_module`, `membership_allocation_client_module`); it
does not load without them. It needs `logoscore`/`logosctl`; embedding it in
the same process as Tauri is a separate task, so the "adapter behind a process
boundary" seam still stands.

What the contract offers:

- `init`, `shutdown`, `health`, `status`;
- `get_address`, `get_display_name`, `set_display_name`;
- `create_conversation` (1:1), `create_group_conversation`,
  `add_group_members`, `list_conversations`, `get_messages`,
  `list_group_members`, `get_debug_data`, `send_message`,
  `set_conversation_nickname`, `delete_conversation`;
- events `message_received`, `message_sent`, `message_delivered`,
  `conversation_created/updated/deleted`, `members_changed`,
  `delivery_state_changed`, `display_name_changed`.

What the contract does not have: **channels, communities, roles, access
rights**. There is only `kind: "direct" | "group"` and protocols such as
`DirectV1`, `GroupV3`. So a channel, a community as "a group of group chats",
roles and BPL are our domain layer and plugins on top of the module until the
module itself grows them.

Transport and format:

- the content topic is built as `/logos-chat/1/<delivery_address>/proto`;
- encryption uses MLS/`logos-chat` protocols (`DirectV1`, `GroupV3`,
  PrivateV1); the protobuf schemas in `chat_proto` include `EnvelopeV1`,
  `DoubleRatchet`, `InboxHandshakeV1` and others;
- this is incompatible with `status-go`: a different transport path, different
  topics, a different account registry (`https://devnet.chat-kc.logos.co` by
  default) and a different envelope format. So the new module and `status-go`
  will coexist as two adapters, not as one decoder "understanding both
  formats";
- the module stores the account key in the instance directory **obfuscated,
  not encrypted**;
- in the current revision `LIBCHAT_PERSISTENCE_ENABLED = false`: conversations
  from a previous session read back as history only (`history_only`) and cannot
  be written to or invited to until a member invites the installation back.
  This is an important limitation for the test application and for future
  history transfer;
- building goes through Nix (`nix build .#lgx`/`.#chat_module`); for a bare
  `cargo build` run `nix run .#generate` first; it needs Qt/CMake/cargo from
  the Nix environment and pre-cached artifacts. `metadata.json` pins Rust
  1.95.0.

What the official `logos-co/logos-chat-ui` interface shows (from its README)
is the reference for Stauri, "the user sees the same thing":

- on the left the conversation list (avatar, preview, time, unread count)
  under the **New chat** button, with your own account card below it showing
  the address and a copy button; in the centre the thread and composer; on the
  right the group roster with **Add members** and the **Details** panel;
- **New chat > Direct message** takes the peer's address; **New chat > Group**
  takes a name and an optional description, **which cannot be changed later**;
  the creator is the only member;
- invitation by address; an add applies about two minutes later, until then
  the member shows as **Waiting to join**, and another add to the same group
  fails—invite everyone in one add;
- **any group member can add members**; the welcome comes from whoever added
  them;
- a person's name is the name they set plus the first eight characters of the
  address; a direct conversation is titled by the peer;
- a group message: one tick—sent, two—at least one member received it;
- conversations from earlier launches appear under **Previous sessions** and
  are read-only; a group comes back once a member invites again.

A separate question is Basecamp/Chat's resource use: when trying to send a
message in the new format the user's fan spun up. That may be the build, logs
or a full Logos node rather than the module itself; measure it separately in
the test application (processes, CPU, memory, logs) and write it down here.

### Embedding the library instead of logoscore

The probe's measurement (~411–418 MB per daemon) is the price not of the
protocol but of how it was launched. The probe brought the stack up the way
Basecamp does: the `logoscore` host and about 11 processes, one per module,
each with its own Qt and runtime. `chat_module` itself is ~43–45 MB, the
`delivery_module` node ~100–105 MB, `package_manager` ~51 MB; the rest is the
host, the RLN modules and IPC. That is unacceptable on a phone, and Stauri has
to support Android and iOS.

So Stauri will not use `logoscore` or `chat_module` at all. `chat_module` is
only a wrapper over the Rust library `logos-messaging/logos-chat`, and Stauri
is already written in Rust (Tauri), so the library is added as an ordinary
Cargo dependency and runs inside the application process—just as `status-go`
does today. What the library offers (checked against the sources
`crates/logos-chat/src/logos.rs` and
`extensions/embedded-logos-delivery/src/lib.rs`):

- **`logos_chat::open(LogosConfig)`**—the whole stack in one call: an
  embedded logos-delivery node, the account registry, SQLCipher storage. The
  README says: *"Independently built clients that call `open` are
  interoperable by construction"*—compatibility with Basecamp is kept because
  the protocol is the same;
- **`IdentityMode::LoadOrCreate`** (the default) keeps the identity and
  conversations in an encrypted database; the key (`DbKey`) is supplied by the
  application—in Stauri it will be derived and kept in Rust/the keyring like
  the other secrets. This seems to remove `history_only`: that comes from the
  module's `LIBCHAT_PERSISTENCE_ENABLED = false` flag, not from the library.
  To be confirmed by the probe. It also fixes the module's obfuscated but
  unencrypted account key;
- **`IdentityMode::Ephemeral`**—everything in memory; good for tests;
- **`open_with_transport<T: Transport>`**—a custom transport instead of the
  embedded node; `LogosConfig` also sets the registry (`set_registry_url`),
  the registry publish mode and `P2pConfig` (currently it shows `preset`,
  `logos.test` by default).

Expected usage (an estimate before measuring): `libchat` + SQLCipher—single
to tens of MB; the main item is the embedded `liblogosdelivery` node (Nim). In
a separate process with Qt it took ~100 MB; embedded, especially in a light
mode (light push + filter without full relay), it should be lighter.
`DeliveryConfig` has such a mode (`Edge`, see §7.1), but `P2pConfig` does not
expose it yet and as of 2026-12-25 it is not reliable for chat.

While `status-go` still runs in the process there will be two Waku nodes.
`status-go` already pulls in `logos_delivery-0.40.0` (visible in its
`nimbledeps`), so in theory `open_with_transport` could hand the chat the node
that is already running. This is a hypothesis: the networks may use different
clusters/shards, and it is worth checking only if two nodes turn out too
heavy. When `status-go` goes away, the second node disappears by itself.

Risks:

- **RLN.** Sending on `logos.test` requires an RLN membership, and according
  to the module's README the RLN chain has no Windows build; mobile may be the
  same. Find out whether a light client using light push needs its own RLN;
  `logos.dev` runs without RLN. If it is a dead end—an issue/PR to Logos;
- **cross-building Nim** (`liblogosdelivery`) for Android and iOS—done for
  `status-go`/nwaku, but not yet verified by us;
- **a pre-1.0 library API** (every crate is `0.1.0`, the protocol is not
  frozen)—pin revisions strictly (see §8).

Fallbacks if the embedded node is still heavy: a node shared with `status-go`
through `open_with_transport`; a light client without relay; an issue/PR to
Logos asking for an edge mode for mobile.

**Rust probe results (2026-12-24, revision `25f062a`):** one embedded process
uses ~97–98 MB RSS idle and ~100 MB under load, 6–15% CPU while exchanging.
That is ~4 times less than the `logoscore` stack (~411–418 MB), but still
noticeable on a phone. The node runs in `Core` mode: `DeliveryConfig` has an
`Edge` mode, but `P2pConfig` from `embedded-logos-delivery` exposes only
`preset`, `port` and `log_level`, so `logos_chat::open` cannot reach `Edge`.
The embedded node also writes `data/messaging.db` into the process's current
working directory, not next to the chat database. Details in §7.1.

## 7. Test applications

Each one is a separate GitHub repository. This is also where its notes
accumulate: what was confirmed, what broke, what had to be worked around.
Documentation in the test repositories (README, CHANGELOG) is written in
English; the Russian plan and its English copy live in `stauri-app/docs/{ru,en}`.

### 7.1. `stauri-logos-chat`—chats in the new format

- **Repository:** `https://github.com/magnus-redkin/stauri-logos-chat`
  (locally `/home/magnus/ETH/stauri/stauri-logos-chat`).
- **What it checks:** two instances/profiles, 1:1, group, then channel and
  community as a grouping; sending/receiving, restart and history,
  compatibility with Basecamp/Chat, message samples of both formats, resources.
- **Notes:**
  - `scripts/build-stack.sh` builds `logosctl` and five `.lgx` files
    (`chat_module`, `delivery_module`, `rln_module`, `rln_lez_module`,
    `membership_allocation_client_module`) from pinned revisions into
    `tmp/stack/`. Nix 2.24.9 fails on the nested flake-input override in
    `logos-delivery-module` (`cannot find flake
    'flake:membership_allocation_client_module'`); this is fixed in Nix 2.30+,
    so the script automatically takes `nixVersions.stable` from nixpkgs (now
    2.35.6).
  - `python3 probe.py roundtrip` passes: both isolated daemons come up, the
    invitation arrives, and messages are delivered in both directions.
    `delivery_state` does drop to `offline` after startup, and the log
    periodically shows `waku metadata: Stream Reset!`, but delivery still
    works so far.
  - `python3 probe.py group` passes with three profiles: `alice` creates
    `Stauri Test Group` (`GroupV3`), invites `bob`, then `bob` invites `carol`;
    each add applies a little over two minutes later (MLS commit delay). All
    three see the same `convo_id`, shared name/description and a complete
    roster; messages from all three arrive with the right `sender`;
    `get_debug_data` agrees on `epoch=2`, the same `epoch_fingerprint`, and
    `sync=synced`.
  - `python3 probe.py restart` confirms the current revision's limitation:
    after a restart every conversation comes back with `history_only: true`,
    the same protocol and an identical message list; `send_message` and
    `add_group_members` fail with `conversation is from a previous session and
    kept for its history only`.
  - Protocol naming quirk: for a direct conversation the initiator reports
    `DirectV1` while the peer reports `GroupV1`; a group reports `GroupV3` on
    every member.
  - Resource measurement per daemon (all module processes included, ~11
    processes): about 411–418 MB RSS idle and active. The largest processes are
    `delivery_module` (~100–105 MB), `chat_module` (~43–45 MB) and
    `package_manager` (~51 MB). During an active exchange (5 messages each
    way), average CPU is ~6–12% per daemon; the idle window right after the
    group run was still noisy on `bob`/`carol` (delivery churn) and is not a
    stable baseline.
  - Captured module responses and reports are in `samples/`:
    `module-responses.json`, `restart-history.json`, `resources.json`.
  - **Compatibility with Basecamp/Chat (2026-12-24):** `probe_compat.py`
    starts the official `chat_module` 0.4.1 (`logosctl`) and the embedded
    `probe-rs` on the same preset and account registry; the full run passes
    on `logos.dev` (the Basecamp preset) and `logos.test`—1:1 in both
    directions (invitation, messages, `sender`) and a group in both
    directions (`GroupV3`, the module processes `V3 WelcomeMessage` about two
    minutes later, rosters converge, messages flow both ways). The devnet is
    lossy from this host for both the embedded and the module node:
    `relayCount` drops to 0, the log shows `No mesh peer for the given pubsub
    topic` and lightpush `dial_failure: ... is not accessible`, a publish
    fails with `Unable to send within the delivery window`, and
    `delivery_state` flaps `online`/`offline`. `probe_compat.py` therefore
    retries message sends (new text) and group invitations (a new group); the
    `logos.test` run needed retries, the final `logos.dev` run passed every
    step on the first attempt (earlier runs lost the embedded group invite at
    the 120 s finalize).
  - For upstream: the `libchat` GroupV3 deferred commit
    (`COMMIT_FINALIZE_TIMEOUT = 120 s`) is effectively single-shot—if the
    publish at finalize fails, the invite is lost; `chat_module` retries a
    send after `NotPropagated`. This belongs in the same list of fixes to
    request from `logos-chat` as `history_only`/persistence.
  - Old Status compatibility is untouched: no Stauri code or `status-go`
    boundary changed; the check lives in the separate `stauri-logos-chat`.
  - Not tested yet: inviting a `history_only` conversation back from a live
    member, long-running stability.
  - **Rust probe (`probe-rs` + `probe_rs.py`)**—`logos-chat` embedded in the
    process through `logos_chat::open`, without `logoscore`/`chat_module`/Qt.
    1:1 (seconds), a three-profile group (roster, three directions) and the
    resource measurement pass. ~97–98 MB RSS idle and ~100 MB under load per
    process, 6–15% CPU—against ~411–418 MB for the `logoscore` stack.
  - **Restart:** `IdentityMode::LoadOrCreate` keeps the address and
    installation, but conversations do not come back usable:
    `save_conversation` is called only for a `GroupV1` join, `load_convo`
    knows only `GroupV1`, and a created direct conversation is not stored at
    all. After a restart the invited side lists conversations with
    `can_send: false` and no `convo_type`—the same `history_only` as the
    module. `libchat` does not store message content itself: the application
    writes it through `message-store`. Upstream `main` has the same
    limitation.
  - **Own storage (point 2, 2026-12-24):** in `probe-rs`, `app.db` sits next
    to `chat.db`. Message bodies go through `message-store` from the same
    `logos-chat` revision (`message_store_*` tables: direction, sender,
    `message_id`, `delivered` marked on `MessageDelivered`); conversations
    go into the probe's own `app_conversations` table: direct/group class,
    protocol, group title and description, members, created and last-activity
    time; `chat_id` equals `convo_id` for now. `probe_rs.py persist` checks
    this across a restart: on the invited side `libchat` keeps only the
    direct conversation live (`GroupV1`, `live: true`, yet `can_send: false`),
    while the direct conversation created by the peer and the `GroupV3` group
    disappear (`live: false`); messages, directions, senders, metadata and
    members read back from `app.db` unchanged. The `history CONVO [LIMIT]`
    and `conversations` commands return the stored data with a `live` flag.
    No `MessageDelivered` events arrived in this devnet run (lossy network);
    the `delivered` flag is covered by `cargo test` unit tests in `probe-rs`.
    When `logos-chat` fixes persistence, the conversation layer will be
    adjusted to it.
  - The embedded node writes `data/messaging.db` relative to the process's
    current directory; the probe starts profiles with `cwd` set to the profile
    directory. Stauri will need control over that path or a library option.
  - **Point 3—`Edge` and data dir (2026-12-24, Edge investigated
    2026-12-25):** `P2pConfig` in `embedded-logos-delivery` carries only
    `preset`, `port` and `log_level`, so the node always runs `Core` and
    writes its store to `data/` under `cwd`, although `DeliveryConfig`
    supports `.mode("Edge")` and `.option("localStoragePath", …)`. A draft
    patch (`mode: String` and `data_dir: Option<String>` on `P2pConfig`,
    passed to `DeliveryConfig`) is at
    `stauri-logos-chat/tmp/upstream-p2p-mode-data-dir.patch` and was checked
    on revision `25f062a` with a local copy of `logos-chat` and
    `liblogosdelivery` `v0.41.0-g686d3b`: with `data_dir` the node creates
    `messaging.db` in the given directory and nothing under `cwd`;
    `mode = "Edge"` reaches the kernel (`relay=false rlnRelay=false
    store=false filter=false lightPush=false peerExchange=true
    rendezvous=false`).
  - **What the `Edge` investigation showed (2026-12-25, library
    `v0.41.0-g686d3b`):** the node finds
    service peers on its own through the `/logos/delivery` interest in
    kademlia (`Service lookup complete service=/logos/delivery found=30`;
    records of both clusters, foreign ones are dropped after WakuMetadata);
    `lightpushCount`/`filterCount` grow to 12–19 within 2–7 s of start,
    then `Live delivery is ready`. Explicit `lightpushnode`/`filternode`
    are not needed. Live delivery works once the filter subscription has
    been installed: with a 3 s pause after joining a conversation the
    message arrives in 0.3–0.7 s. Two things break `Edge ↔ Edge`:
    - **receive, a ~1 s window after a new subscription:** the filter
      subscription delta for a new content topic leaves `edgeFilterSubLoop`
      only after `EdgeFilterSubLoopDebounce = 1 s`, while backfill marks a
      topic subscribed while live delivery is already ready as `Online`
      from the moment of subscription (`newRecord`: `live and liveSince <=
      at`). A message published in that window (`hello-from-bob` in
      `roundtrip` is sent 60 ms after the invitation arrives) is lost
      forever—neither live delivery nor history returns it. If live
      delivery comes up after the subscription instead (Edge start:
      `filterCount` is 1 first, then 2), the record is `Offline` and
      backfill returns the message only after ~65 s (`DelayExtra` 5 +
      `variance` 20 + `ArchiveTime` 20 + `variance` 20);
    - **send:** `Edge` has no relay of its own, so publishing goes through
      mix lightpush (`anonymityLevel=Preferred`: up to two attempts with
      `MixReplyTimeout = 5 s`, then MixWindow 10 s) and the plain lightpush
      fallback. On `logos.test` the mix reply often does not arrive within
      5 s (the message may still be published, and the retry gets
      `Dropping already-seen message`), while plain lightpush picks among
      all discovered service peers and can hit an unreachable or hung one
      (`dial_failure … is not accessible` after 10 s, or the response read
      ends with a connection reset after 26 s); the 15 s delivery window
      from the timestamp expires (`Failed to send message … Unable to send
      within the delivery window`, `age=22–26s` in the log).
    `Core` has neither problem: `roundtrip` in `Core ↔ Core` with no pause
    passes. `Edge ↔ Core` (embedded client in `Edge` ↔ embedded client in
    `Core`) passes both directions with a 3 s pause: hello in 0.7 s, reply
    in 0.5 s. Conclusion: an upstream PR to `logos-chat` with `mode`/`data_dir`
    is premature—`logos-delivery` needs the `Edge` fixes first (the receive
    window in `edgeFilterSubLoop` and backfill, and reliable sending
    without relay), otherwise `Edge` is not fit for chat; `data_dir` can be
    proposed separately, it is useful in `Core` too. No PR exists also
    because GitHub is not authenticated.
  - **A reproducible build environment and the exact `0.39.1`
    (2026-12-25):** earlier runs used `liblogosdelivery` `v0.41.0-g686d3b`
    from `delivery_module`, while `logos-chat` `25f062a` pins
    `logos-delivery` `991d9dff` (`v0.39.1-g991d9d`), so the wrong pair was
    being tested. `stauri-logos-chat/env/` now holds a flake with pinned
    `logos-chat`, `logos-delivery`, `nixpkgs` and `rust-overlay`;
    `scripts/env-fetch.sh` downloads everything once (on this machine IPv6
    to Fastly breaks TLS, so `scripts/env-ipv4-prefetch.py` fetches sources
    over IPv4 and adds them to the store after a sha256 check; crates come
    from `~/.cargo` if the network refuses), and
    `scripts/env-build.sh reference|trace|edge` builds offline.
    `reference` is the library as `logos-chat` ships it (log level
    `FATAL`), `trace` is the same library with `TRACE` and the patches in
    `env/patches/logos-delivery/`, `edge` is the same library plus the
    `logos-chat` patch for `mode`/`data_dir` and the `p2p-mode` feature in
    `probe-rs`. Each build has a `manifest.json` (revisions, sha256 of the
    library and `probe-rs`, version, log level, patches, toolchain) and an
    `env.sh`; each run copies the manifest into its directory, writes a
    header into the log and records every event in `events.jsonl`.
    Findings:
    - **the `logos.test` preset in `0.39.1` is stale:** the six
      `node-0x.*.logos.test.status.im` nodes have rotated keys since (their
      peer ids and mix keys match the `0.41.0` preset), every dial ends in
      `Noise handshake, peer id don't match!`, and there are 0 relay peers.
      The patch `0001-logos-test-preset-current-fleet.patch` carries over
      the peer ids, mix keys and kad bootstrap nodes (port 30304) from
      `0.41.0`; without it `reference` cannot join the live network;
    - **the `scripts/matrix.py` matrix without the VPN (2026-12-25, 10
      runs per configuration, 60 s wait, `PROBE_LOG_LEVEL=DEBUG`; all runs
      went directly through `wlp0s20f3`, no tunnel, and the network path is
      written into the run header):** `Core ↔ Core`—10/10;
      `Edge ↔ Core` (`Edge` receiving) with no pause—1/10;
      `Edge ↔ Edge` with no pause—3/10, with a 3 s pause—10/10;
      `Edge ↔ Edge` on `0.41.0`—4/10 both with and without the 3 s pause.
      On `0.39.1` the losses are always the same: `hello-from-bob` leaves
      0.2–0.6 s after `conversation_started` and lands in the subscription
      window; a `Core` sender (relay, ~0.2 s) almost always lands in it, an
      `Edge` sender (lightpush takes longer) less often. Sending on `0.39.1`
      never failed without the VPN (0 errors in 40 sends from `Edge`), while
      on `0.41.0` 9 of 20 runs still have `Failed to send message` (mix
      window, `delivery window`): the earlier send problems are a property
      of `0.41.0`, not of the VPN. On `0.41.0` the 3 s pause does not help:
      4 of 10 runs never saw the invitation within 60 s (from history it
      comes after ~65 s), one lost the reply;
    - **the mechanism in `0.39.1` differs from `0.41.0`:** the
      subscription to a new content topic leaves after
      `EdgeFilterSubLoopDebounce = 1 s`; Store catch-up is done by
      `startupCatchUp`, which takes `cutoff` when the pass starts and
      queries `[since, cutoff)`, and `checkStore` runs only when receive
      readiness changes (`updateReceiveReadiness`). If the topic is added
      to an already healthy shard, readiness does not change, `checkStore`
      is not called, the `cutoff` has passed, and a message from the window
      is lost forever. The fix in `logos-delivery` (per-topic catch-up on
      subscribe) is patch `0002`, see below;
    - **per-topic catch-up on subscribe — patch
      `0002-catch-up-topic-on-subscribe.patch` and the matrix after it
      (2026-12-25):** in `stauri-logos-chat/env/patches/logos-delivery/`;
      it changes only `recv_service.nim` (`0.39.1`). On
      `ContentTopicSubscribedEvent` the receive service records the
      subscribe time. In `Core` the catch-up runs at once when relay is
      `READY` and a Store peer is known; in `Edge` it runs when the filter
      confirms the subscription (`OnFilterSubscribeEvent`, emitted by
      `waku_filter_v2/client.nim` after a successful RPC). While the live
      path of the topic is not ready, it waits in `pendingTopicCatchUps`
      and is caught up on the transition to online
      (`updateReceiveReadiness`). The Store query covers one topic over
      `[since − DelayExtra, now + DelayExtra]`: hashes first
      (`includeData: false`), then the missing messages via
      `getMissingMsgsFromStore` and `processIncomingMessage(..., History)`—
      the same path as `checkStore`. The query repeats after
      `TopicCatchUpRetryPeriod` = 2 s (a message may reach the archive
      later); duplicates are dropped through `recentReceivedMsgs`. The
      matrix on the `trace`/`edge` builds with patches `0001` and `0002`
      (10 runs each, no VPN, `wlp0s20f3`): `Core ↔ Core`—10/10 (hello
      0.74–1.72 s); `Edge ↔ Core` p0—10/10 (hello 0.97–6.75 s);
      `Edge ↔ Edge` p0—10/10 (hello 0.77–2.45 s); `Edge ↔ Edge` p3—10/10
      (hello 0.65–0.94 s). Every `Edge ↔ Core` and `Edge ↔ Edge` p0 run
      has recovered `source=history` messages in the logs (1–5 per run);
      the 3 s pause is no longer needed. A hello up to 6.75 s is the case
      where the message reached the archive only before the second query.
      The `0.41.0` problem (mix window, `TopicRecord`, ~1 s window) is not
      fixed by this patch—it has a different mechanism; the patch targets
      `0.39.1`.

    - **the `logos.dev` preset in `0.39.1` is stale too—patch `0003` and
      the Basecamp acceptance (2026-12-29):** the keys of the
      `delivery-0x.*.logos.dev.status.im` nodes in `991d9dff` are older
      than the nightly `logos-delivery` (2026-12-22): `probe-rs` and Stauri
      did not join `logos.dev` (no invitation arrived, `Unable to send
      within retry time window`). The patch
      `0003-logos-dev-preset-current-fleet.patch` carries over `mixnodes`,
      `kadBootstrapNodes` and `entryNodes` from the nightly
      `LogosDevConf`; after it `probe-rs roundtrip` on `logos.dev` passes,
      and the Stauri ↔ Basecamp 0.4.2 acceptance (Basecamp with
      `LOGOS_CHAT_DELIVERY_PRESET=logos.dev`, Stauri with
      `STAURI_LOGOS_PRESET=logos.dev`) passes in both directions for a 1:1
      (`16c06d9e…`: the Stauri message is visible in Basecamp and the
      Basecamp reply reaches Stauri) and for a GroupV3 group (`cf70c29c…`:
      Welcome in Basecamp about 2 minutes after creation, messages in both
      directions); Basecamp replies on `logos.dev` go out on the first
      attempt, no retries were needed. On a node send error the embedded
      transport emits `DeliveryReport` with `delivery_info: None`, but
      `logos-chat` silently ignores it—the app gets no send-failure event,
      so an automatic resend in Stauri needs an upstream change in
      `logos-chat` (ask for a send error/event); for now retries are manual
      only (as in `probe_compat.py`).

### 7.2. `logos-delivery`—message delivery

- **Repository:** *(not created)*
- **What it checks:** publishing and receiving by topic, two processes on one
  machine, keys, behaviour without peers, offline catch-up after a restart.
- **Notes:** *(empty so far)*

### 7.3. Channels and communities as in Logos

- **Repository:** *(no separate one needed: the probe is `stauri-logos-chat`,
  acceptance is `stauri-app/tests/interop/`)*
- **What it checks:** channel = Logos group, 1:1 = direct channel, a
  community as a grouping of channels in the Stauri UI; exchange Stauri ↔
  Logos Basecamp/Chat in both directions for 1:1 and a group (creation,
  invitation, roster, delivery, `history_only` after a restart). Roles and
  mandatory access control come later, in special mode.
- **Notes:** *(empty so far)*

### 7.4. The wallet and Nomos

- **Repository:** *(not created)*
- **What it checks:** reading balances and history, then signing; separately,
  what of that is available at all without running a node.
- **Notes:** *(empty so far)*

### 7.5. Storage (Codex)

- **Repository:** *(not created)*
- **What it checks:** whether channels need it at all; if they do, the cost of
  storing history and catching up.
- **Notes:** *(empty so far)*

### 7.6. Notes—a core module of Stauri

- **Status (2026-12-29, done):** a permanent core module alongside Messaging
  and Wallet. The `stauri-dapp-notes` plugin and its host functions (`notes_*`,
  `note_export`) are gone; the Notes UI is a native Stauri section
  (`NotesLeft`/`NotesMain`, a "Notes" item in the sidebar and mobile menu).
  Commands `notes_list`, `notes_put`, `notes_remove`, `notes_refresh`,
  `notes_transport_command`, event `notes-changed`. History is read page by page
  by cursor; a `messages.new` signal for the notes chats triggers a pull. The
  Logos transport is the next step.
- **Requirement:** notes are read in their current state from any device
  (desktop and phone) without a synchronisation procedure. The local log is a
  cache; on opening the section, returning to the window and on a live event
  the module itself reads the history by cursor (all pages) and merges records
  by LWW `(lamport, device)`; unsent records are flushed in the background
  with retries. There is no "Sync" button.
- **Format:** only the new one (`NoteRecord` v2); old plugin notes are not
  migrated. Storage: `<data>/notes/<network>/<keyUid>/` (keyed by the Rust
  session, fix C2).
- **Transport:** Status—the personal chat `sha256(public key)` and the
  community channel (as now, but with full pagination and live updates);
  Logos—through the Logos module, a "Notes" group (2026-12-31, reworked). The
  Logos identity for notes is bound to the profile, not to the installation:
  the Logos account key is derived from the profile seed (`derive_account_seed`
  — SHA-256 of the domain `stauri-logos-account-v1|` and the normalised
  mnemonic), so a profile has one Logos address on all its devices. In
  `logos-chat` the account endorses an installation (the installation key
  lives in `chat.db`, the endorsement is published to the account log before
  saving; an installation from the old random identity is dropped together
  with `chat.db`), and every installation of the account joins the group via
  `signers_for_participant`. The "Notes" group with the marker
  `stauri-notes:v1` in its description (`notes_logos.rs`) is created on demand
  with the own account as a participant; a new device of the same profile adds
  itself on open (`add_accounts_to_group_blocking`) with no address input and
  no "Devices" panel (removed). The records are the same JSON `NoteRecord`s;
  on a membership change the whole log is queued again (`requeue_all`),
  because MLS gives a new member only the messages sent after it joined. The
  group is hidden from the chat list. Limitation of the pinned `libchat`: a
  created GroupV3 does not survive a restart—the records stay in `app.db` and
  are readable, and a send after a restart goes through Status.
- **Sending a note to a contact:** in the notes list, the right-click menu and
  the "⋮" button (mobile layout) offer "Send note"; the recipient is picked
  from the unified Status and Logos contact list (`rosterEntries`: mutual
  Status contacts plus Logos direct chats, a Logos contact row carries the
  address and the conversation `chatId`). The note goes as a chat message to
  the chosen correspondent (title and text separated by a blank line) via
  `messaging_send`; the user does not see which transport the conversation
  uses. The same list is shown by "Search contact".
- **Coexistence:** during the transition both transports are read, and writes
  go to the active one (Logos when available; a Logos refusal falls back to
  Status).

## 8. Building and pinning

The modules are research-grade and revisions move often. Build the
`.so`/`.lgx` with a script modelled on `sync-android-native.sh`, pin exact
commits (the module, `logos-chat`, `delivery_module`, the RLN chain,
`logosctl`) and keep the build next to the project rather than "the latest from
the branch": otherwise "it worked yesterday" becomes the norm.

Once the library is embedded (§6), we build not `.lgx` files but:

- **the Rust part**—the `logos-chat` crate (revision in Stauri's
  `Cargo.lock`) as a `src-tauri` dependency, built by ordinary `cargo` for
  every Tauri target;
- **`liblogosdelivery`** (Nim)—by a separate script from a pinned revision,
  following `libstatus.so`/`libsds.so`:
  - Linux/Windows—next to `libstatus` in `src-tauri/binaries/`;
  - Android—`src-tauri/binaries/android/arm64-v8a/`, copied into `jniLibs`
    by `scripts/sync-android-native.sh`;
  - iOS—a static library/xcframework, with the Tauri iOS build on a GitHub
    Actions macOS runner; signing certificates and profiles live in GitHub
    secrets, not in the repository;
- in CI the native library is stubbed for `cargo test`, as `libstatus.so` is
  today; unit tests do not bring up the network.

## 9. Decisions and open questions

Decided (2026-12-24):

- Four formats: RSS, Status, Logos, Stauri. The primary one is Logos; RSS and
  Status are normalised into the Logos model ("superset": what is missing goes
  to the UI or into the text).
- Channel = Logos group; 1:1 = direct channel; community = group of channels
  (M:N). Channel creation and metadata are as in Logos. A Stauri user sees what
  a Basecamp Chat user sees.
- Legacy status-go is a separate, replaceable adapter module; in the first
  stage normalisation without network migration.
- The full Stauri mode, two-way TG/Discord/WhatsApp and a PR to Logos come
  after channels.
- Android and iOS must be supported. Stauri does not use
  `logoscore`/`chat_module`; it embeds the Rust library `logos-chat`
  (`logos_chat::open`) in its own process; final once the Rust probe is
  measured.

Decided (2026-12-29):

- The main goal is 1:1 chats and channels in both formats, old Status and new
  Logos, transparent to the user; the adapter chooses the format.
- Notes is a permanent core module alongside Messaging and Wallet; current
  state from any device without a synchronisation procedure; new format only,
  old notes are not carried over.
- Messaging has no roles and no BPL labels; they are separate modules later,
  if needed.
- `status-go` stays for now: it runs in parallel with the Logos module.
- Status fields in a Logos channel appear as a "superset" in the UI/text.

Open:

- How to store communities: only locally in Stauri, or later publish metadata
  (a control channel, a Logos extension).
- The real memory use of the embedded stack, whether the node has a light
  mode, whether a node shared with `status-go` is needed.
- RLN on mobile and cross-building `liblogosdelivery` for Android/iOS.
- The address and installation survive a restart with `LoadOrCreate`;
  `libchat` restores conversations only in part (`GroupV1` join), so the
  probe keeps its own storage in `app.db` (2026-12-24). How to derive `DbKey`
  from the Stauri profile.
- How special mode is switched on: control messages or a PR to the Logos
  protobuf/contract.
- Who verifies clearance and how: an owner/admin signature at the start, an
  external issuer later.
- Whether the declassification log records the exact clearance level or only
  the fact of a downgrade.
- Token-gated roles as a separate condition later; do not pull them into the
  base plugin.
- The Notes transport in Logos: a separate "Notes" group or a topic derived
  from the profile key—decide after checking how the Logos identity behaves on
  two devices of one profile.
