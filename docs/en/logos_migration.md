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

### Two message formats

Stauri has to tell the old format (status-go) from the new one
(logos-chat-module). An important clarification from the module research: this
is not just two envelopes in one Waku stream. The new module uses a different
transport path and different content topics (`/logos-chat/1/...`), its own
identity and account registry, its own protocols (`DirectV1`, `GroupV3`) and
its own encryption. Therefore:

- old messages are received by the existing `status-go` adapter—we do not
  break it;
- new messages are received by the new adapter through `logos-chat-module`;
- "understand the format" means identifying the backend/source of a chat at
  the adapter boundary and normalising the message into one domain model, not
  guessing the format from bytes in the old stream;
- unknown/unsupported messages are logged and must not break reception of old
  ones.

## 2. Stauri's domain model: chat first

- **Chat** is the primary entity. Types: direct (1:1), group, channel
  (broadcast). Stauri keeps its own stable local `chatId`; transport IDs and
  topics are adapter details. The type is extensible so new module types fit
  without a rewrite.
- **Community** is an aggregate reference: name, description, a list of chat
  IDs, possibly community-level roles. It does not create chats inside itself
  and does not own them; a chat may belong to no community or to several.
- **Channel** in chat-first is a chat with broadcast semantics. The current
  `logos-chat-module` has only `direct` and `group`, so a channel and a
  community will have to be built in the domain/adapter until the module
  grows them itself.
- **Legacy status-go maps into this model through the adapter:** community → an
  aggregate (group of chats), channel → chat. The hidden technical community
  stays inside the status-go adapter; new chats through logos-chat do not
  need it.
- **RSS and other flat sources** keep living without a community.

## 3. Roles and mandatory access control (second stage)

Chats, Channels and Roles first; mandatory access control after them. But the
extension points are laid down from the start.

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

## 4. What to put in the base layer before plugins

Plugins must not merely draw badges; they must make decisions the core is
obliged to enforce. So the base implementation already needs extension points
that by default allow everything:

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
   storage, Basecamp resource use. Started; results below.
2. **Test application** `stauri-logos-chat` in a separate GitHub repository:
   two profiles, 1:1, group, then channel and community as a grouping, capture
   format samples, check compatibility with Basecamp/Chat, restart, resource
   use.
3. **Recognising the old and new format in Stauri**: two adapters, message
   normalisation, a backend mark on each chat; old chats are not broken.
4. **Chat-first domain model**: chat primary, community an aggregate reference;
   mapping of the old status-go scheme; no roles or labels yet.
5. **Extension points in the core**: policy port, events, plugin storage,
   label and log fields; everything allowed by default.
6. **The Roles plugin**: custom roles, grants, revocations, log; token-gated
   as an optional condition later.
7. **The BPL plugin**: chat labels, clearance in membership, explicit
   declassification with the checkbox, shared signed log; then key separation
   by level when the transport supports it.
8. **Gradual replacement of status-go** for new chats; old ones stay on the
   old adapter until parity. The wallet is a separate adapter and later.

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

A separate question is Basecamp/Chat's resource use: when trying to send a
message in the new format the user's fan spun up. That may be the build, logs
or a full Logos node rather than the module itself; measure it separately in
the test application (processes, CPU, memory, logs) and write it down here.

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
  - Not tested yet: compatibility with Basecamp/Chat, inviting a
    `history_only` conversation back from a live member, long-running
    stability.

### 7.2. `logos-delivery`—message delivery

- **Repository:** *(not created)*
- **What it checks:** publishing and receiving by topic, two processes on one
  machine, keys, behaviour without peers, offline catch-up after a restart.
- **Notes:** *(empty so far)*

### 7.3. Communities and channels on top of chat-first

- **Repository:** *(not created; possibly part of `stauri-logos-chat`)*
- **What it checks:** a community as an aggregate of chats, a channel as a
  broadcast chat, roles and mandatory access control.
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

## 8. Building and pinning

The modules are research-grade and revisions move often. Build the
`.so`/`.lgx` with a script modelled on `sync-android-native.sh`, pin exact
commits (the module, `logos-chat`, `delivery_module`, the RLN chain,
`logosctl`) and keep the build next to the project rather than "the latest from
the branch": otherwise "it worked yesterday" becomes the norm.

## 9. Open decisions

- How to represent a channel in `logos-chat-module`, which has only
  direct/group: a group chat with a broadcast flag, a separate wrapper, or wait
  for module support.
- How to store a community: only in Stauri/the adapter, or publish metadata in
  a control chat.
- Who verifies clearance and how: an owner/admin signature at the start, an
  external issuer later.
- Whether the declassification log records the exact clearance level or only
  the fact of a downgrade.
- Token-gated roles as a separate condition later; do not pull them into the
  base plugin.
