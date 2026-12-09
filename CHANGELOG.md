# Changelog

Все заметные изменения Stauri. Секции генерирует `scripts/release-changelog.sh`
из Conventional Commits; новые версии идут сверху.

## [0.5.9] — 2026-12-09

### Новое
- удаление профиля с этого устройства (`b8a77a0`)
- плагин Notes 0.3.1: экспорт заметок через системный диалог сохранения
- три темы — светлая, приглушённая (dim) и тёмная (`6c7530f`)
- выбор получателя в поле «Кому» (`d0005f2`)
- меню сообщения — изменить, копировать, удалить, переслать (`f18f8f1`)
- поле ввода растёт вместе с текстом (`360570b`)
- stickToBottom — лента следует за концом, пока пользователь внизу (`87b99f0`)
- подтягивать лог при открытии плагина Notes (`d6a9f2e`)
- убрать блок ENS из редактора профиля (`9b50d95`)

### Исправления
- служебные чаты Notes не показываются в списке чатов (`713b258`)
- версия pnpm только из packageManager (`18748de`)
- «Обмен» — обе подписи «Выберите токен» (`30ac4a1`)
- список балансов не исчезает при опросе раз в 3 с (`d6f8ead`)
- лента не перезагружается при фоновых обновлениях (`b510797`)

### Документация
- перевод ENS-раздела, таблица вместо ASCII, TODO на трёх языках (`f9da357`)
- шаги синхронизации, раздел «Загрузить» с QR, ссылки-кнопки (`697d80c`)
- «каталога имён нет» вместо «поиска нет» (`ed06262`)
- как купить .stateofus.eth — валюты, таблица и плагин (`4e2e110`)
- README по новой структуре — ядро, плагины, АКК (`10c0ab5`)
- флаг flakes у nix build для libsds arm64 (`0682d43`)
- путь libsds для ванильной сборки (`6dacfd2`)

### Тесты
- интеграционный тест синхронизации двух устройств (`a86da12`)

### Прочее
- node 24 и экшены на node24, pnpm из packageManager (`df46168`)
- убрать мёртвый код регистрации из профиля (`82c8c8e`)
- QR-код из docs/ копируется в static/docs при сборке (`91067dd`)

## [0.5.8] — 2026-12-02

### Новое
- eth_signTypedData_v4 со сводкой структуры (`5b14341`)
- фокус в пароле и Enter в диалоге ENS (`03c1c79`)
- окно называется Stauri Web3; ENS не обещает коммит там, где его нет (`3b16a09`)
- Stauri Web3 на входе, Ctrl+Q из плагина, честная готовность в ENS (`d617c82`)
- регистрация .stateofus.eth из плагина ENS (`ae5b98c`)
- тема Stauri доезжает до UI плагина в iframe (`4a736f3`)
- разделитель панелей — волосяная линия с утолщением под курсором (`1c76d7b`)
- тёмная тема в духе Remix Dim и по умолчанию (`22d358b`)
- нейтральные темы в духе Remix и Etherscan, новая тема Blue (`b0fa195`)
- personal_sign и eth_sendTransaction через диалог Stauri (`44acfd8`)

### Исправления
- диалог ENS грузит аккаунт до цены и закрывается (`e8e1194`)
- владелец .stateofus.eth читается у регистратора Status (`7da6600`)
- занятость .stateofus.eth — у status-go, а не у реестра ENS (`9e11f3b`)
- установка сериализована, активация переживает непустой каталог (`b9430ac`)
- убрать старый блок dark, перекрывавший палитру Dim (`a2cb78d`)

### Прочее
- ванильный upstream вместо патча (`0cdef36`)
- лог ответа регистратора для .stateofus.eth (`4e7fe73`)

## [0.5.7] — 2026-11-30

### Новое
- каждое подключение показывает диалог выбора аккаунта (`f50f930`)
- connect/chainChanged и legacy-поля провайдера (`6cd4fbd`)
- read-only методы через RPC-форвардер (`9cecb4b`)
- wallet_switchEthereumChain для активной сети (`7064f15`)
- согласие на подключение кошелька — этап 1 (`a422715`)
- мост кошелька для окон dApp — этап 0 (`a67e973`)

### Исправления
- повторный запрос подключения после ответа не спрашивает снова (`587e8af`)
- один диалог на одинаковые запросы и аккаунт выбран заранее (`36fd278`)
- ошибки как JSON-RPC и без зацикливания (`ca3777c`)
- ждать ответа пользователя до 10 минут (`56c9dee`)
- диалог подключения подгружает аккаунты сам (`2f2f5a4`)
- окно dApp допускает любой http(s)-origin (`56e3923`)
- локальный контекст в капабилити и видимая диагностика (`c227909`)
- ACL видит URL IPC, а не страницы (`df9b1f9`)
- IPC в окно dApp через message handler, а не fetch (`abf8371`)
- legacy методы провайдера и диагностика моста (`b9d6de4`)
- диалог согласия не открывался (`fd1fb35`)
- включить libstatus.dll в установщик (`7e5c548`)

### Тесты
- капабилити покрывает все origin, которые называет Tauri (`3229ffa`)

### Прочее
- лог постановки запроса в очередь (`5509024`)
- логи очереди запросов кошелька (`23b4886`)

## [0.5.6] — 2026-11-29

### Новое

- **Market стал плагином.** Встроенный раздел удалён вместе с `market.rs` и
  `fetchMarketData`: Market ставится из своего репозитория, как любой другой dApp,
  и иконки в основной навигации больше нет.
- **Установка короткой ссылкой.** В поле адреса можно вставить
  `https://github.com/owner/repo`, его страницу `releases/latest` или адрес
  манифеста — всё сводится к `manifest.json` в корне репозитория, поэтому ссылка
  не меняется от версии к версии.
- **Обновления плагинов.** Адрес установки запоминается; Stauri сравнивает версии
  по манифесту, показывает права, которые добавляет новая версия, и ставит её
  только после подтверждения — предыдущая удаляется сразу. Новый модуль должен
  загрузиться в песочнице до того, как заменит рабочий.
- **Notes на Nim** (`stauri-dapp-notes`): журнал заметок с синхронизацией через
  личный чат и канал сообщества; записи сливаются по lamport-часу, удаление —
  надгробие.
- **ENS на Nim** (`stauri-dapp-ens`): покупка имени `.eth` — квота, `commit`,
  ожидание `minCommitmentAge`, `register`. Аккаунт, цена и пароль подтверждаются
  в Stauri; песочница не видит ни пароля, ни транзакций, которые могла бы
  подменить. Секрет коммита хранится 0600, прерванная покупка продолжается без
  второго коммита.
- **Хостовые функции кошелька** для плагинов: `ens_quote`,
  `ens_register_request`, `ens_request_status` за правом `wallet:ens-register`.
- Примеры в форме установки заполняют адрес репозитория.

### Исправления

- **Windows: системный прокси.** Stauri находит прокси из реестра, а loopback
  исключён: ленты RSS и Market снова работают в сетях, где без прокси нет выхода.
- **Плагины:** пустая страница в Common (модуль Vite грузился без
  `allow-same-origin`), потерянная ошибка открытия, секция, не открывавшаяся с
  иконки, и три поля адреса вместо одного.
- **CI:** версия Rust-тулчейна в workflow совпадает с `rust-toolchain.toml`,
  поэтому rustfmt и clippy устанавливаются; дерево отформатировано, замечания
  clippy устранены, линт фронтенда чист.
- `release-windows.ps1` сохраняется с BOM: PowerShell 5.1 больше не спотыкается о
  кириллицу.

## [0.5.5] — 2026-11-27

### Added
- Windows build: the application is built on Windows (NSIS installer,
  `scripts/release-windows.ps1`), while `libstatus.dll` and `libsds.dll` are
  cross-built on Linux by `scripts/build-windows-native.sh`. The recipe and the
  flags are in `docs/BUILDING.md` §9.
- External feeds refresh on their own: a subscription older than 15 minutes is
  refetched when opened and in the background every 15 minutes, so RSS and
  Telegram rows no longer stay at the items they had when they were added.

### Changed
- The main window is fitted to the monitor at start. A 1200×900 window on a
  1280×800 display used to extend under the taskbar, which hid the chat
  composer; it is now shrunk and centred only when it does not fit.
- `docs/BUILDING.md` is in English.

### Fixed
- A contact request we send no longer opens with Accept/Reject. The direction is
  taken from the contact state, or from the author of the request message when
  the contact record has not arrived yet; the chat shows "Contact request sent.
  Waiting for acceptance." and the composer stays closed until the other side
  answers.
- Market data loads again: CoinGecko answers 403 to requests without a
  descriptive User-Agent, and `reqwest` sends none by default. The client now
  identifies itself, which also restores the USD values in the wallet.
- Windows: status-go reply strings are released with the allocator that produced
  them (the mingw CRT behind `libstatus.dll`, not the MSVC one), so the heap is
  no longer corrupted after `InitializeApplication`.

## [0.5.4] — 2026-11-25

### Added
- Telegram channels as a source: a "TG channels" block in the dApps panel with
  `t.me/eveningprophet` and `t.me/dovlatov_sergei`. A channel is added in one
  click and the app switches to its chat.
- Feed entries keep their formatting: paragraphs, line breaks, bold, italic,
  underline, strikethrough, code, quotes and lists. Links open in the system
  browser; images are dropped. The markup is reduced in Rust to a safe tag set
  before it reaches the interface.
- A badge with the number of new entries on a feed row in the chat list; opening
  the feed clears it.
- The channel feed is rendered as white bubbles on the section background, with
  the author of every comment shown, so a channel reads like a normal chat.

### Changed
- Adding a feed returns at once: the subscription is stored first and fetched in
  the background, and "Loading feed..." shows until the entries arrive. Three
  attempts with a growing pause plus a six-second connect timeout replace the
  single long request that made a Telegram channel take a minute to connect.
- The ENS name becomes the profile's `preferred-name` when the profile has not
  chosen one; `display-name` is left as the user typed it and is no longer
  overwritten. Contacts receive the ENS name after registration or attaching.
- Long posts and comments in a channel collapse to four lines and expand on
  click.
- The update check runs at start, when the profile section is opened, and once a
  day instead of every hour.

### Fixed
- Own messages are always "You", in a direct chat and in a channel: keys are
  compared by their X coordinate, so the compressed form a channel carries and
  the uncompressed form settings keep are recognised as the same identity. On
  Android the public key is recovered from settings when the login signal omits
  it.
- A name is shown as its `.eth` name rather than the random three-word alias
  status-go generates.
- The unread badge on a channel no longer comes back after the 10-second poll:
  the counter was cleared only in the built list, not in the previews the list is
  rebuilt from.
- The "Copy" button on the seed phrase says "Copied" for thirty seconds and
  reports a failure instead of claiming success.
- `status-go`: `CloseAccounts` refuses while a profile is active or the node is
  running, and its mobile export answers with the standard response envelope.
  Both points came out of the upstream review of the patch.

## [0.5.3] — 2026-11-24

### Added
- A domain switch in the profile ENS block: `.stateofus.eth` (the default) and
  `.eth`. A regular `.eth` name owned by one of the profile's wallets can be
  attached to the profile — the registry owner and the address record are
  checked, and attaching costs nothing. Registering `.eth` names inside Stauri
  is not available yet; the screen says so instead of failing after the password.
- Invites and names typed into "join by invite" are recognised as ENS names:
  `name.eth`, `name.stateofus.eth` and a bare label are sent as a contact
  request to the chat key recorded on the name.
- Registration now writes the profile's chat key into the resolver record.
  Earlier builds wrote the paying wallet's key, so a contact request to such a
  name went to a key nobody holds. A repair command (`update_ens_public_key`)
  rewrites the record of a name registered by an older build.
- `docs/en/ens_eth.md`: what registering, renewing and managing `.eth` names
  inside Stauri needs, in stages. Linked from the TODO in all four About pages.
- `scripts/clean-disk.sh`: a dry-run-first cleanup of build artefacts inside the
  repository; it never touches `binaries/`, the keystores or the user's data.

### Changed
- The ENS block is cleared when the profile editor opens: a price, a "taken"
  answer or a "Name registered" banner from a previous visit no longer stays on
  screen.
- Icon rail order: Home, Profile, Chat, Wallet, dApps, Market.
- The "Edit profile" link is gone from the left profile pane — the pencil in the
  header and the Profile tab already open the editor.
- The CHANGELOG is in English, starting from this release.

### Fixed
- Android: `libstatus.so` and `libsds.so` are packaged from
  `src-tauri/binaries/android/<abi>/` and synced into the generated project, so
  a build no longer starts with "the backend is not running"; the manifest no
  longer carries a broken `networkSecurityConfig` attribute.
- Profile creation on Android: when the login signal carries no key uid, it is
  read from settings instead of leaving a profile nobody can open, and a backend
  that is not running is reported as such instead of "the backend created no
  profile".
- RPC failures show the real message instead of `[object Object]`.
- A back arrow on the new-profile PIN screen returns to the previous step.
- The suggested route is logged when a transfer or a registration is refused —
  addresses, calldata and fees, no secrets — so a refusal can be told apart from
  a route built for the wrong sender.

## [0.5.2] — 2026-11-23

### Added
- Attaching the ENS name owned by the profile wallet: after restoring from a
  phrase the name is not lost — the ENS screen recognises it as this profile's
  and offers "Attach to this profile" with no transaction and no deposit.
- A "Stauri v. <version>" line on the profile: the build version, plainly
  visible, and a re-check for updates on click — the background check runs once
  an hour.

### Fixed
- One way to sign in on both platforms: what you type is the PIN (digits on the
  phone, a password on the desktop), and the envelope is created silently after
  login. The screen no longer asks to "create a PIN" after the "password" — the
  same thing, twice.
- A successful restore from the phrase opens the profile and leaves the recovery
  screen: before, the session opened on the backend while the interface stayed on
  the password field.
- A node crash after login (`node.crashed`) turns into a message instead of an
  endless hang while the messenger starts; "seed phrase not saved" no longer stays
  red after a successful restore.
- A wrong password on the recovery screen no longer leaves you on the same field:
  the screen moves itself to choosing "new local copy", where the "Existing
  profile / New local copy" tabs live, together with the rule: an old password is
  not checked against the new rules, new ones are checked against the platform's.
- "Save name settings" stays on the profile and says "Saved" — instead of going
  to Home, which read as an error.
- Deleting a local copy wipes it only if the profile really is local.

### Changed
- Default display name for a new profile: "Stauri User" → "New stauri user".

## [0.5.1] — 2026-11-22

### Added
- English documentation became the primary one: complete translations of every
  document in `docs/en/` (architecture, Web3 IM, comparison, auth and sync,
  networks and balances, providers and dApps, the ACC scheme, tests), and the
  links in `README.md` point to the English versions.
- The "About Stauri" screen: every section carries several links — to the
  internal document and to an external source (Status, Waku, Logos, ENS).
  External links open in the system browser, internal ones in an app window.

### Changed
- The `about.md` files in all four languages were rewritten: eight short sections
  with no technical detail — Web3 IM, the Status network, password and seed
  phrase, Stauri vs Status, the status-go patch, ENS, device sync, TODO/DONE.
- Creating a profile from an already open session logs out first: otherwise
  `waitForLogin` fires on a stale flag and the next login runs under the previous
  profile (`failed to open database`).
- On the name creation screen the field takes focus with its value selected — one
  Backspace clears it whole.

### Fixed
- A wrongly entered PIN is cleared after a refusal: the next taps begin a new
  entry instead of appending to what was already there.
- While a profile is being created the PIN pad shows a busy indicator instead of
  empty space: hashing the password and starting the node take seconds.

## [0.5.0] — 2026-11-21

### Added
- Syncing over the local network: two devices find each other automatically, six
  digits on both screens confirm it is the same connection, and the transfer goes
  over an encrypted channel. A USB cable is the fallback when Wi-Fi is
  unavailable.
- Profile on the login screen: a list of profiles with display names, and a
  choice to go to the creation wizard (PIN → seed phrase → name; everything but
  the PIN can be skipped).
- Separate Android builds: release (Stauri, mainnet) and dev (Stauri.dev, Sepolia,
  its own package id) install side by side; `reset-test-clients.sh SA` clears only
  dev, and the release profile with real funds and ENS is out of the script's
  reach.

### Changed
- PIN: 5–12 digits on the phone, trivial sequences rejected; 8–64 characters of
  four classes on the desktop. The strength check runs at creation only, and any
  saved PIN can still be opened.
- On the desktop the app locks when minimised to the tray, not when switching
  between windows.
- Syncing is now two-step: the profile is transferred only after Sync is pressed
  on both devices.

### Fixed
- The profile name in the list now updates after a change.
- Pairing errors carry the real reason instead of a generic "pairing failed".

## [0.4.1] — 2026-11-15

### Changed
- Strict password rules when creating a profile and when signing in: at least 8
  characters, upper- and lowercase Latin letters, a digit and a symbol. A
  confirmation field at creation. Profiles with a weaker password stop opening —
  this is a deliberate requirement, not a regression.
- Comments in the sources were translated into English and brought to a standard
  form (`docs/COMMENT_STYLE.md`): modules and functions documented by the rules of
  Rust, TypeScript and shell.

### Added
- A clean environment for checking a release: `scripts/clean-env.sh` and the
  `STAURI_DATA_DIR` / `STAURI_CONFIG_DIR` variables start a build with a separate
  profile without touching the working one.

## [0.4.0] — 2026-11-15

A stable release. The code matches `0.4.0-beta` (tag `v0.4.0-beta`); only the
version differs. The release exists to test auto-update: an installed beta should
receive 0.4.0 through `releases/latest`, which does not serve prereleases.

## [0.4.0-beta] — 2026-11-12

### Build and release
- move the workflow into the app repository (`51f67af`)

### Other
- align .gitignore with the actual layout (`e73d07c`)

### Untyped
- android start (`7695264`)
- new char scheme (`ddfbe69`)
- README (`523f706`)
- Initial import: Stauri app (Tauri + Svelte 5) (`aa70fd5`)
