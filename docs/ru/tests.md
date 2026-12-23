# Тестирование Stauri

Документ описывает, что и как тестируется, почему выбраны именно эти
инструменты и где проходят границы между уровнями тестов.

Актуальные числа на 2026-12-02: **242 Rust-теста**, **437 frontend-тестов в
43 файлах**, 1 E2E-сценарий.

## 1. Уровни

| Уровень | Инструмент | Что проверяет |
|---|---|---|
| Rust unit | `cargo test` | Конфигурация сети, форвардер, оба прокси, подпись и маршруты, парсеры лент, вычищение секретов |
| Frontend unit | Vitest + happy-dom | Сторы, утилиты, обёртки `statusFetch`, разбор ошибок |
| Frontend component | Vitest + `@testing-library/svelte` | Svelte-компоненты (формы, списки) |
| E2E | Playwright | Запуск Tauri, старт `status-backend`, отрисовка и ввод пароля |
| Окно десктопа / interop (Linux, вручную) | `agent-desktop` | Реальное окно Tauri и официальные клиенты Status/Logos; см. §8 |

Граница: **unit-тесты не запускают `status-backend`**. Всё, что требует
реального бэкенда, — либо мокается, либо уходит в E2E, либо проверяется руками
(§5).

## 2. Rust unit-тесты

Живут в `#[cfg(test)]`-модулях рядом с кодом, а не отдельными файлами: тест на
`split_signature` лежит в `router.rs`, тест на `validate_username` — в `ens.rs`.

```bash
cd src-tauri
cargo test
```

Покрытие по модулям (🔒 — файл в `src/core/`, ядро безопасности):

| Модуль | Тестов | Что проверяет |
|---|---|---|
| `transfer.rs` | 17 | Сборка `sendTxArgs`, кодирование ERC-20 `transfer`, точность суммы, снятие `0x` только с подписи, одинаковость аргументов для оценки комиссии и отправки |
| 🔒 `credentials.rs` | 16 | Раунд-трип PIN → пароль, разные PIN дают разные ключи, неверный PIN не проходит тег |
| 🔒 `pairing.rs` | 16 | Строка подключения, коды подтверждения, отказы на мусорных входах |
| 🔒 `lanpair.rs` | 8 | Обнаружение и шестизначный handshake, отказ при неверном коде |
| `logging.rs` | 11 | Вычищение ключей из URL, JSON-полей, `user:pass@`, разрывов между `write` |
| `router.rs` | 11 | Разбор 65-байтной подписи, нормализация `v` 27/28 → 0/1, извлечение хэшей из обоих сигналов |
| `swap.rs` | 10 | Список сетей, `min_amount_out` при проскальзывании, отказ тестовым сетям, `tokenKey` |
| `providers.rs` | 13 | SSRF-фильтр (loopback, частные, link-local), разбор RSS/Atom и HTML Telegram, лимит записей |
| `ens.rs` | 9 | Валидация имени, разные формы имени для `ens_ownerOf` и `ens_expireAt`, `tokenKey`, параметры маршрута |
| `opener.rs` | 8 | Схемы `http(s)`/`mailto`, диплинк `t.me` для поста, отсутствие диплинка для похожего хоста |
| `config.rs` | 11 | Сети, `data_dir_suffix`, fallback RPC URL, `save_network` (пресет пишется, другие ключи сохраняются, незнакомая сеть не создаёт файла) |
| 🔒 `rpc_proxy.rs` | 6 | Проксирование JSON-RPC, 503 без upstream, 502 от мёртвого, секрет в пути, смена upstream без рестарта |
| `invite.rs` | 5 | Разбор ссылок SIM, varint через границу байта, мусорный payload |
| 🔒 `seed.rs` | 3 | Разбор ответа `settings_getSettings`, отказ на конверте вместо фразы |
| 🔒 `error.rs` | 3 | Виды ошибок, сериализация |
| `dapp.rs` | 2 | Метка окна: стабильна и безопасна |
| 🔒 `surface.rs` | 2 | Состав `core/` не изменился; поверхность команд не расширилась молча |
| `profile.rs` | 6 | Аватар: размер, тип, запись под каталог профиля |
| `commands.rs` | 1 | Тело `InitializeApplication` использует `dataDir`, а не выдуманное поле |
| 🔒 `backend.rs` | 1 | Имя и поиск библиотеки |
| `updater.rs` | 1 | camelCase в `UpdateInfo` |

Чего не покрыто (и почему):

    Реальная работа status-backend — это E2E или ручная проверка.

    Сетевые вызовы Router (сборка маршрута, подпись, отправка) — нужен
    живой бэкенд с балансом; проверяется руками по §5.4.

    `reqwest` к upstream — только через мок-сервер в тестах `rpc_proxy`.

## 3. Frontend unit-тесты (Vitest)

Конфигурация — в `vitest`-секции `vite.config.js`: среда `happy-dom`,
`setupFiles: ['./src/test-setup.ts']` (мок `$lib/i18n`, возвращающий ключ
вместо перевода).

```bash
pnpm test          # один прогон
pnpm test:watch    # наблюдение
pnpm test:e2e      # Playwright
pnpm tests         # frontend + rust подряд
```

### 3.1. Что мокается

| Мок | Зачем |
|---|---|
| `@tauri-apps/api/core` (`invoke`) | Не запускать Rust-команды |
| `@tauri-apps/plugin-http` (`fetch`) | Не ходить в сеть |
| `@tauri-apps/plugin-websocket` | Не открывать `/signals` |
| `$lib/status/api` / `$lib/status/wallet` | Изолировать стор от status-go |
| `$lib/status/messaging` | Изолировать список чатов от бэкенда |
| `$lib/utils/user` | Подменить определение «своё сообщение» |
| `./statusStore.svelte` | Изолировать стор от глобального состояния |
| `$lib/i18n` | Вернуть ключ вместо перевода |

`walletStore.test.ts` мокает **`$lib/status/wallet`**, а не `$lib/status/api`:
обёртки кошелька переехали в `wallet.ts`, и мок `api` их больше не перехватывал
— вызовы уходили в настоящий `statusFetch`. Эта ошибка уже была и стоила
зелёных тестов, которые ничего не проверяли.

### 3.2. Что покрыто по файлам

| Файл | Тестов |
|---|---|
| `stores/chatsStore.test.ts` | 51 |
| `stores/connectionStore.test.ts` | 30 |
| `entry/entryFlow.test.ts` | 20 |
| `utils/amount.test.ts` | 19 |
| `status/api.test.ts` | 18 |
| `utils/assetGroups.test.ts` | 18 |
| `stores/feedsStore.test.ts` | 16 |
| `utils/password.test.ts` | 16 |
| `utils/totalBalance.test.ts` | 16 |
| `stores/statusStore.test.ts` | 14 |
| `utils/tokens.test.ts` | 14 |
| `status/credentials.test.ts` | 12 |
| `stores/navStore.test.ts` | 12 |
| `sections/home/aboutSections.test.ts` | 11 |
| `status/messaging.test.ts` | 11 |
| `status/http.test.ts` | 10 |
| `stores/walletStore.test.ts` | 10 |
| `utils/explorer.test.ts` | 8 |
| `utils/format.test.ts` | 8 |
| `sections/auth/PasswordInput.test.ts` | 7 |
| `sections/auth/ProfileLoginBlock.test.ts` | 7 |
| `status/profile.test.ts` | 6 |
| `stores/sendStore.test.ts` | 6 |
| `sections/auth/NetworkPicker.test.ts` | 5 |
| `status/channelRights.test.ts` | 5 |
| `status/contactState.test.ts` | 5 |
| `stores/contactsStore.test.ts` | 5 |
| `utils/displayName.test.ts` | 5 |
| `utils/markdown.test.ts` | 5 |
| `locales.test.ts` | 4 |
| `sections/auth/MainEntryScreen.test.ts` | 4 |
| `sections/profile/NetworkInfo.test.ts` | 4 |
| `i18n-locale.test.ts` | 3 |
| `sections/contacts/ContactsLeft.test.ts` | 3 |
| `status/channelKind.test.ts` | 3 |
| `status/invite.test.ts` | 3 |
| `sections/chat/ChatLeft.test.ts` | 2 |
| `sections/home/aboutMarkdown.test.ts` | 2 |
| `status/akk.test.ts` | 2 |

Что именно важно в покрытом:

    walletStore — адреса из accounts_getAccounts (!chat), метаданные из
    getTokensForActiveNetworksMode, нулевые балансы не отбрасываются,
    три состояния rpcError, сброс, ключи цен.

    connectionStore — порядок запуска, wroteProviders, перезапуск ноды,
    восстановление, `switchNetwork` (список профилей и сеть заменяются из
    ответа команды; при отказе состояние не трогается)
    createAccount с keyUid и без.

    totalBalance — mainnet-сети, цена без токена и токен без цены,
    точность bigint, разделитель ключа.

    sendStore — классификация отказов: шесть различимых текстов вместо
    «Failed».

    statusStore — processSignal (node.login, node.stopped, messages.new),
    resetState, setNetworkInfo.

    http — успех, пустой ответ, HTTP-ошибка, невалидный JSON,
    error строкой и объектом.

### 3.3. Правила написания

    Один тест — одно утверждение (или одна логическая группа).

    Моки в beforeEach, vi.clearAllMocks() — чтобы тесты не влияли
    друг на друга.

    Не тестировать внутренности, только публичное поведение стора.

    Если тест требует status-backend — это не unit, это E2E или ручная
    проверка.

    Сортировки — только с компаратором: `.sort()` без него сортирует
    лексикографически, и `[1, 10, 56]` остаётся в том же порядке, отчего
    тест «проходит», ничего не проверяя. Уже случалось дважды.

## 4. E2E-тест (Playwright)

Конфигурация — `playwright.config.ts`. Запускает `pnpm tauri dev`, ждёт
`http://localhost:1420`, работает с окном.

```bash
pnpm test:e2e
pnpm test:e2e:ui
```

Покрыт один сценарий (`tests/e2e/app-flow.spec.ts`): приложение поднимается,
появляется заголовок «Stauri», виден ввод пароля, пароль вводится, кнопка
действия доступна.

Чего не покрыто (и почему):

    Полный логин с реальным status-backend — долго и нестабильно:
    первый вход перезапускает ноду.

    Кошелёк, отправка, ENS, Swap — требуют профиля и денег.

Проверки реального окна десктопа через `agent-desktop` и межклиентские
playbook-сценарии выделены в отдельную ручную группу: см. §8.

## 5. Ручные проверки

Некоторые вещи нельзя проверить автоматически без реального
`status-backend` и сети. Их проверяют руками.

### 5.1. Чистый профиль

    Удалить ~/.local/share/com.magnus.stauri-app/mainnet.

    pnpm tauri dev, создать аккаунт, залогиниться.

    В логах искать [restart], node.stopped, configureWalletRpc.

    Открыть Wallet: балансы должны быть без hasError.

### 5.2. Повторный вход

    Не удаляя dataDir, перезапустить приложение.

    В логах не должно быть перезапуска ноды (провайдер уже в БД,
    wroteProviders === false).

    Балансы должны загрузиться сразу.

### 5.3. Форвардер

```bash
S=$(cat ~/.config/com.magnus.stauri-app/rpc-proxy.secret)
curl -s --noproxy '*' -X POST "http://127.0.0.1:43057/$S/1" \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"eth_blockNumber","params":[]}'
```

Должен вернуть `{"result":"0x..."}`. Без секрета в пути — `404`, и это
правильное поведение.

### 5.4. Денежные операции

Проверяются только реальными деньгами, по шагам:
перевод ETH → перевод ERC-20 (`decimals ≠ 18`) → обмен → регистрация имени.

Автоматизировать их нельзя: результат зависит от сети, а цена ошибки —
реальные средства. Поэтому путь проверяется сначала на минимальной сумме.

## 6. Чего не хватает (TODO)

    Интеграционный тест на порядок запуска с реальным status-backend
    (сейчас — только моки).

    Тест на `waitForNodeStopped` по таймауту: функция не бросает, но
    теста на это нет.

    Тест на `swapStore` и `ensStore`: сейчас они покрыты только через
    Rust-тесты и ручную проверку.

    Покрытие `rpc_proxy` на реальном upstream (сейчас — на мок-сервере).

    E2E-сценарий входа целиком, хотя бы на тестовой сети.

## 7. Инварианты

    Unit-тесты не запускают status-backend.

    E2E не проверяют бизнес-логику — только отрисовку и базовый ввод.

    Всё, что зависит от сети и кэшей status-go, проверяется руками.

    Моки — только на границах (`api.ts`, `wallet.ts`, `http.ts`, `invoke`),
    не внутри стора.

    Тест, который проходит при сломанном коде, хуже отсутствующего:
    перед правкой теста надо проверить, что он падает на старой версии.

## 8. Тесты с agent-desktop и официальными клиентами

Отдельная медленная группа, запускаемая **вручную**. Она не входит в CI и не
заменяет unit-тесты, Playwright E2E и `tests/integration/`.

### 8.1. Два вида проверок

- **Локальный smoke десктопа** (`tests/interop/scenarios/stauri-entry.sh`):
  настоящее окно Tauri присутствует, дерево доступности содержит `webarea` и
  элементы входа. Проверка только читает окно.
- **Playbook'и interop с официальными клиентами**
  (`tests/interop/scenarios/*.md`): запускаются Stauri и официальный Status
  Desktop или Logos Basecamp/Logos; заявка в контакты и сообщения
  отправляются в обе стороны, результат проверяется в обоих реальных окнах
  через `agent-desktop`.
- **Автоматический interop 1:1** (`tests/interop/scenarios/status-desktop-1to1.sh`):
  подключается к запущенному Status Desktop с выделенным профилем
  (`-d=interop`) или запускает его сам, запускает Stauri с изолированными
  каталогами данных/конфигурации, отправляет заявку в контакты по ссылке
  профиля, принимает её в Status Desktop и обменивается сообщениями 1:1 в обе
  стороны. Сообщение Stauri → Status Desktop проверяется в дереве доступности
  Status Desktop; сообщение Status Desktop → Stauri — распознаванием
  скриншота окна Stauri (`tesseract`), потому что WebKitGTK отдаёт элементы
  управления, но не текст сообщений.

`agent-desktop` (npm-пакет `agent-desktop`, Apache-2.0) управляет нативными
окнами через API доступности ОС; на Linux используется AT-SPI, он работает с
WebKitGTK/Tauri. Проверено на ALT Linux X11 с `agent-desktop` 1.4.1:
`list-apps` показывает бинарник Stauri как `tauri-app`, а `snapshot --app
tauri-app -i --compact` возвращает `webarea` и кнопки входа. Qt/QML-клиентам
нужен `QT_ACCESSIBILITY=1`; некоторым всплывающим окнам Qt — `--headed`.

### 8.2. Когда запускать

- Не на каждом коммите и не в CI: запуск двух клиентов и ожидание доставки
  через Waku медленный и зависит от графической сессии.
- Перед каждым релизом и после важных изменений входа/профилей, чатов и
  каналов, контактов, смены сети или адаптера Logos.
- По запросу, вручную.

### 8.3. Как запускать вручную

```bash
pnpm test:interop --check       # agent-desktop, графическая сессия, клиенты
pnpm test:interop --list        # запускаемые сценарии и playbook'и
pnpm test:interop stauri-entry  # локальный smoke окна Stauri (приложение запущено)
STATUS_INTEROP_PASSWORD='...' \
  pnpm test:interop status-desktop-1to1   # автоматический interop 1:1 с Status Desktop
```

`status-desktop-1to1` подключается к запущенному Status Desktop с
`-d=<profile>` или запускает его сам (каталог AppImage, `QT_ACCESSIBILITY=1`).
Профиль сохраняется между запусками и не сбрасывается (позже в нём может
лежать тестовый баланс); пароль передаётся через `STATUS_INTEROP_PASSWORD` или
запрашивается, в репозитории не хранится. Нужен `tesseract` с английскими
данными. Stauri работает с изолированным профилем; `--keep` сохраняет логи и
скриншоты, `INTEROP_STAURI_DIR` переиспользует сохранённый профиль. В
Status-профиле во время прогона принимаются ожидающие заявки в контакты.

Для остальных сценариев с официальными клиентами выполняйте
`tests/interop/scenarios/status-desktop-chat.md` или
`tests/interop/scenarios/logos-basecamp-chat.md` через skill `interop-tests`
или `desktop-e2e`, либо вручную. Всегда используйте временные
`STAURI_DATA_DIR`/`STAURI_CONFIG_DIR` (или `scripts/clean-env.sh`) и отдельный
тестовый профиль официального клиента; никогда — реальный профиль.

### 8.4. Почему они не заменяют `tests/integration`

`tests/integration/` управляет `libstatus.so` напрямую через
`libstatus_node.py` и проверяет RPC, контакты, каналы, кошелёк, seed, заметки
и другое поведение протокола без GUI. Эти тесты быстрее, детерминированнее и
покрывают внутренности, недоступные UI-тесту. Тесты с agent-desktop проверяют
видимый пользователю результат и совместимость с официальными клиентами; эти
уровни дополняют друг друга.
