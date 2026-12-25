# Словарь: сообщения Logos в Stauri

Рабочий словарь терминов по переходу Stauri на формат сообщений Logos.
Обновлён: 2026-12-25. Термины даны так, как они пишутся в коде и логах;
объяснение — по-русски. Где термин проверен на коде или в прогоне, указано,
где именно. Подробности и журнал решений — `docs/ru/logos_migration.md`.

Слои снизу вверх: **сеть** (libp2p) → **доставка** (`logos-delivery`, бывший
Waku) → **чат** (`libchat` из репозитория `logos-chat`) → **Stauri** (своё
хранение, UI).

## 1. Stauri и окружение

- **Stauri** — наш клиент (Tauri 2 + Svelte 5). Сейчас говорит со Status через
  `status-go`; переходит на Logos, chat-first.
- **`status-go` / `libstatus.so`** — бэкенд Status, загружается в процесс
  Stauri как библиотека. Старый формат сообщений; уйдёт со временем, но
  совместимость со «старым Status» сохраняем.
- **Четыре формата** — RSS, Status, Logos, Stauri. Основной — Logos.
- **Канал = группа Logos**, **1:1 = direct-канал**, **сообщество** — группировка
  каналов в UI Stauri (в Logos такой сущности нет).
- **Logos Basecamp** — официальное настольное приложение Logos (Qt); внутри —
  модули, чат — **Logos Chat**.
- **`logoscore` / `logosctl`** — ядро модулей Logos и его консольный клиент;
  в каждом модуле отдельный процесс. Зонд `probe.py` ходит через `logosctl`.
- **`chat_module`** — официальный модуль чата (у нас 0.4.1), зависит от
  **`delivery_module`** (узел доставки). Поставляются пакетами **`.lgx`**.
- **`stauri-logos-chat`** — наш тестовый репозиторий, где механику Logos
  отрабатываем до переноса в Stauri.
- **Зонды:**
  - `probe.py` — через `logosctl` и официальный `chat_module`;
  - `probe-rs` — Rust-программа, `libchat` встроен прямо в процесс (как будет
    в Stauri); `probe_rs.py` — его сценарии (`roundtrip`, `group`, `restart`,
    `persist`, `resources`);
  - `probe_compat.py` — встроенный `probe-rs` ↔ официальный `chat_module`.
- **Профиль** (`alice`, `bob`, `carol`) — отдельный каталог состояния одного
  клиента зонда.
- **`app.db`** — собственная база `probe-rs`: сообщения (через
  `message-store`) и таблица бесед `app_conversations`. Прообраз хранения в
  Stauri.
- **`chat.db`** — зашифрованная (SQLCipher) база `libchat`: личность и
  состояние бесед.
- **`messaging.db`** — база узла доставки (очередь отправки, состояние
  backfill). Без `localStoragePath` ложится в `data/` текущего каталога
  процесса.

## 2. Чат: `libchat` / `logos-chat`

- **`logos-chat`** — репозиторий `logos-messaging/logos-chat`; внутри
  **libchat** (протокол чата, Rust) и обвязка. Закреплён в зонде на ревизии
  **`25f062a`**.
- **`logos_chat::open(LogosConfig)`** — запуск всего стека одним вызовом:
  встроенный узел доставки + реестр + хранилище.
- **`open_with_transport`** — то же, но со своим транспортом вместо
  встроенного узла.
- **`LogosConfig`** — настройки клиента (база, ключ, реестр, `P2pConfig`).
- **`P2pConfig`** — настройки встроенного узла, которые `libchat` пробрасывает
  наружу. Сейчас только `preset`, `port`, `log_level`; **`mode` и `data_dir`
  нет** — это наш черновой патч.
- **`DbKey`** — ключ шифрования `chat.db`; в Stauri будет жить в Rust/keyring.
- **`IdentityMode`** — `LoadOrCreate` (личность в базе, переживает
  перезапуск) или `Ephemeral` (всё в памяти).
- **Реестр** (`set_registry_url`) — служба, где публикуются ключевые пакеты
  для приглашений.
- **Адрес** — публичный идентификатор пользователя в чате (выдаёт `ready`).
- **`convo_id`** — идентификатор беседы в `libchat`. **`chat_id`** — наш
  идентификатор чата в Stauri; пока равен `convo_id`.
- **Классы бесед:** `direct` (1:1) и `group`.
- **Протоколы бесед:**
  - **InboxV2** — «почтовый ящик» пользователя: туда приходят приглашения;
  - **`DirectV1`** — 1:1; внутри это `GroupV1` из двух участников;
  - **`GroupV1`**, **`GroupV3`** — группы; `GroupV3` на MLS (openmls).
- **Delivery address** — хэш (blake2b) от идентификатора подписанта или беседы;
  из него получается content topic (см. §3). Пример:
  `/logos-chat/1/80d26b2061c1/proto`.
- **Приглашение (invite)** — кадр в InboxV2 получателя, после которого он
  входит в беседу и подписывается на её адрес.
- **События (`Event`)**: `ConversationStarted`, `MessageReceived`,
  `MessageDelivered` (подтверждение доставки), `MembersChanged`.
- **`live` / `can_send` / `history_only`** — жива ли беседа в `libchat`, можно ли
  в неё писать; `history_only` — беседа, оставшаяся только как история
  (после перезапуска `libchat` теряет часть бесед — поэтому у нас свой слой).
- **`message-store`** — расширение `logos-chat` для хранения сообщений; мы его
  используем в `app.db`.
- **`embedded-logos-delivery`** — расширение `logos-chat`, которое запускает
  узел доставки внутри процесса. Отсюда `P2pConfig` → `DeliveryConfig`.

## 3. Доставка: `logos-delivery` (бывший Waku / nwaku)

### Библиотека и обвязка

- **`logos-delivery`** — сетевой слой (Nim), бывший `nwaku`. Собирается в
  **`liblogosdelivery.so`**.
- **`logos-delivery-rust-bindings`** — Rust-обвязка (крейт `logos-delivery`);
  ищет библиотеку по **`LOGOS_DELIVERY_LIB_DIR`** и при старте проверяет
  версию (`logosdelivery_version()`, не ниже `MIN_LIBRARY_VERSION`).
- **`DeliveryConfig`** — настройки узла в обвязке: `preset`, `mode`,
  `tcp_port`, `log_level`, `wait_for_connection`, `option(key, value)` для
  любого другого поля конфигурации ядра.
- **Строка версии** — `v<версия>-g<короткий хэш>`, например
  `v0.41.0-g686d3b`. По ней видно, из какого коммита собрана библиотека.

### Сеть, адресация

- **Preset** — готовый набор настроек сети: **`logos.dev`** (кластер 3,
  devnet) и **`logos.test`** (кластер 2, testnet). Задаёт входные узлы, узлы
  Store, mix-узлы, bootstrap kademlia.
- **Cluster id** — номер сети; узлы чужого кластера отбрасываются после
  обмена метаданными.
- **Шард / pubsub topic** — подканал сети, например `/waku/2/rs/2/0`
  (кластер 2, шард 0). **Autosharding** — шард вычисляется из content topic.
- **Content topic** — тема приложения внутри шарда; на неё подписываются и
  по ней фильтруют. У чата — `/logos-chat/1/<адрес>/proto`.
- **WakuMessage** — единица доставки: payload, content topic, timestamp.
- **`msg_hash`** — хэш сообщения (pubsub topic + сообщение). При
  `anonymityLevel` выше `None` в логах INFO/ERROR пишется `withheld`.

### Режимы узла

- **`Core`** — полный узел: участвует в relay-меше, обслуживает других
  (filter, lightpush, peer exchange), объявляет себя в `/logos/delivery`.
- **`Edge`** — лёгкий клиент: без relay и без услуг; отправляет через чужой
  lightpush, принимает через чужой filter. В логе:
  `relay=false … filter=false lightPush=false peerExchange=true`. Подходит
  для телефона, но зависит от сервисных узлов. Состояние на 2026-12-25 —
  `docs/ru/logos_migration.md` §7.1.

### Протоколы

- **Relay (GossipSub)** — распространение по мешу: каждый узел пересылает
  соседям. **Меш** — набор соседей по шарду. `relayCount` в логе — их число.
- **Lightpush** — «опубликуй за меня»: клиент отдаёт сообщение сервисному
  узлу, тот публикует в меш. Есть **legacy lightpush** (старая версия
  протокола).
- **Filter** — «присылай мне сообщения по этим темам»: подписка у сервисного
  узла, тот пересылает совпадения. Поддерживается ping'ами (каждые 30 с).
- **Store** — архив сообщений на узлах Store; запрос истории по теме и
  интервалу.
- **Peer exchange (PX)** — запрос списка пиров у другого узла.
- **Metadata (WakuMetadata)** — обмен кластером и шардами при подключении.
- **Сервисный узел** — узел, который предоставляет filter/lightpush/store
  другим.

### Обнаружение пиров

- **discv5** — обнаружение узлов по UDP (в `logos.test` включено, в
  `logos.dev` выключено).
- **Kademlia (Kad DHT)** — распределённая таблица; через неё ищутся сервисы.
  **kad bootstrap nodes** — стартовые узлы (порт 30304).
- **Service discovery, `/logos/delivery`** — сервис в kademlia: каждый узел
  регистрирует к нему интерес, а сервисные узлы ещё и объявляют себя.
  **Delivery advert** — объявление: кластер, возможности, шарды. В логе:
  `Service lookup complete service=/logos/delivery found=30`.
- **Entry nodes** — статические входные узлы preset (порт 30303).
- **Service slot** — явно заданный узел для протокола (`lightpushnode`,
  `filternode`, `storenode`, `peer-exchange-node`); иначе выбор из найденных.
- **Peer store** — что узел знает о пирах: адреса, протоколы, шарды.

### Mix (анонимность отправителя)

- **Mix** — смешанная сеть: сообщение идёт через цепочку mix-узлов, чтобы
  сервисный узел не знал IP отправителя.
- **Sphinx** — формат пакета mix. **SURB** — заготовленный обратный маршрут
  для ответа. **Exit** — последний узел цепочки; при `exit_is_dest` им
  является сам lightpush-узел.
- **Mix pool** — известные mix-узлы; публиковать можно от 4.
- **`anonymityLevel`** — `None` (без mix), `Preferred` (сначала mix, потом
  обычный путь), `Required` (только mix). В наших прогонах — `Preferred`.
- **Ограничение размера** — в один mix-пакет помещается ~3,2 КБ; крупнее —
  `Message too large for mix, handing it to the plain send path`
  (приглашения ~5,6 КБ идут без mix).
- **Mix RLN** — защита mix от спама через RLN; в preset выключена
  (`Mix runs without Mix RLN`).

### RLN

- **RLN (Rate-Limiting Nullifier)** — доказательство с нулевым разглашением,
  ограничивающее частоту сообщений без раскрытия отправителя. Нужно членство.
  В `logos.dev` и `logos.test` сейчас выключено (`rlnRelay=false`); на
  мобильных — открытый вопрос сборки.

### Отправка (send service)

- **Send service** — очередь отправки в messaging API. **Delivery task** —
  одно сообщение в очереди.
- **Цепочка процессоров** — Mix → Relay (в `Core`) → Lightpush (последний
  запасной).
- **`DeliveryWindow` = 15 с** — сколько после timestamp сообщения разрешено
  пытаться его распространить; дальше `Failed to send message … Unable to
  send within the delivery window`. Причина: валидаторы и Store отвергают
  сообщения, отстоящие от их часов больше чем на 20 с.
- **`MixWindow` = 10 с** — часть окна, которую `Preferred` тратит на mix.
- **`MixReplyTimeout` = 5 с** — ожидание ответа на одну mix-попытку.
- **`AttemptTimeout` = 5 с** — предел одной lightpush-попытки (dial + RPC).
- **`RetryInterval` = 1 с** — пауза между попытками.
- **Propagated / sent** — `Message successfully propagated` (сервисный узел
  принял) и `Message successfully sent` (подтверждено Store).
- **Store validation** — проверка, что сообщение появилось в Store
  (`StoreValidationWindow` = 30 с); при промахе — повтор.
- **`Dropping already-seen message`** — сервисный узел уже видел это
  сообщение (например, mix-попытка дошла, но ответ потерялся).

### Приём (recv service, backfill)

- **Live delivery** — приём в реальном времени: relay в `Core`, filter в
  `Edge`. В логе `Live delivery is ready` / `… is down`.
- **`source=live` / `source=history`** — сообщение пришло в реальном времени
  или из Store.
- **Backfill** — догон пропущенного из Store по каждой подписанной теме.
- **`TopicRecord` `Online` / `Offline`** — для темы: live покрывает её с
  отметки времени / пропуск с отметки, его надо добрать из Store.
- **`DelayExtra` = 5 с, `ArchiveTime` = 20 с, `MaxMessageTimestampVariance`
  = 20 с** — запасы backfill: на установку подписки, на попадание в архив,
  на расхождение часов. Из них ~65 с задержки истории в `Edge`.
- **`edgeFilterSubLoop`** — цикл `Edge`, приводящий filter-подписки к
  желаемым; **`EdgeFilterSubLoopDebounce` = 1 с** — пауза перед каждым
  проходом. **`edgeFilterConnectionLoop`** — ping подписанных узлов.
- **Окно ~1 с** — найденный 2026-12-25 дефект `Edge`: сообщение в новую тему,
  отправленное до установки filter-подписки, не приходит ни live, ни из
  истории (backfill считает тему `Online` с момента подписки). Так в
  `0.41.0`; в `0.39.1` причина другая — см. ниже.
- **`startupCatchUp`, `cutoff`** (`0.39.1`) — догон из Store: проход берёт
  `cutoff` = текущее время в момент старта и запрашивает `[since, cutoff)`;
  `FirstRunHistory` = 24 ч, `BackfillOverlap` = 40 с. Сообщение позже
  `cutoff` этим проходом не забирается.
- **Готовность приёма, `updateReceiveReadiness`, `checkStore`** (`0.39.1`)
  — готовность = есть live-путь (relay или здоровая filter-подписка на
  каждом подписанном шарде) и Store-пир. `checkStore` (новый проход
  догона) вызывается только при её смене; тема на уже здоровом шарде
  смены не вызывает.
- **Догон темы при подписке (`0002-catch-up-topic-on-subscribe.patch`)**
  (`0.39.1`) — исправление окна: при добавлении темы запоминается время
  подписки, и после появления live-пути темы (relay `READY` в `Core` или
  `OnFilterSubscribeEvent` в `Edge`) из Store добираются её сообщения за
  `[since − DelayExtra, now + DelayExtra]`, повтор через
  `TopicCatchUpRetryPeriod` = 2 с.
- **`OnFilterSubscribeEvent`** — событие `waku_filter_v2/client.nim` после
  успешного RPC подписки на filter; несёт `pubsubTopic` и список
  `contentTopics`. По нему `Edge` узнаёт, что filter-подписка темы активна.

### Здоровье узла

- **`calculateConnectionState`** — строка лога с `relayCount`,
  `lightpushCount`, `filterCount`. В `Edge` `filterCount` — минимум
  filter-узлов по подписанным шардам.
- **`HealthyThreshold` = 2** — сколько узлов нужно, чтобы шард считался
  здоровым.
- **`connectionStatus`** — `Disconnected` / `PartiallyConnected` /
  `Connected`.
- **Topic health** — `UNHEALTHY`, `MINIMALLY_HEALTHY`,
  `SUFFICIENTLY_HEALTHY`, `NOT_SUBSCRIBED`.

## 4. libp2p (транспорт под всем)

- **libp2p** — сетевая библиотека: соединения, потоки, протоколы.
- **Peer id** — идентификатор узла; `16Uiu2…` (secp256k1) или `12D3Koo…`
  (ed25519). В логах сокращается: `16Uiu2...77wTk9`.
- **Noise handshake, `peer id don't match!`** — при установке шифрованного
  соединения узел предъявил другой ключ, чем записан в multiaddr. Так
  выглядит устаревший preset: ключи флота сменились (ротация), а в
  библиотеке старые peer id.
- **Ротация ключей флота** — смена peer id и mix-ключей узлов
  `node-0x.*.logos.test.status.im`; в `0.39.1` preset старый, в `0.41.0`
  актуальный.
- **Multiaddr** — адрес вида `/ip4/1.2.3.4/tcp/30303/p2p/<peer id>` или
  `/dns4/…`.
- **TCP, QUIC** (`quic-v1`, lsquic), **yamux** (мультиплексирование потоков),
  **identify** (обмен списком протоколов), **NAT traversal**.
- **Dial** — установка соединения; `outcome=exhausted/timedOut/connected`.
  Много неудачных dial на `127.0.0.1`/`192.168.*` — пиры объявляют
  приватные адреса; это шум, не ошибка нашего узла.

## 5. Логи

- **chronicles** — библиотека логов Nim. Уровни: `TRACE`, `DEBUG`, `INFO`,
  `NOTICE` (`NTC`), `WARN`, `ERROR` (`ERR`), `FATAL`.
- **Два уровня логов:**
  - **на этапе сборки** (`chroniclesLogLevel`) — всё ниже него вырезается из
    бинарника навсегда. Во flake `logos-chat` стоит **`FATAL`**;
  - **во время работы** (`log_level`, у зонда `PROBE_LOG_LEVEL`) — фильтр
    внутри того, что осталось.
  Поэтому подробные логи требуют своей сборки библиотеки.
- **`topics=`** — подсистема в строке лога (`waku filter client`, `send
  service`, `recv backfill`…).
- **`PROBE_TRACE`** — трассировка Rust-части `probe-rs` (`tracing`) в stderr.

## 6. Ревизии и сборка

- **Закрепление ревизии (pin)** — точный коммит зависимости, чтобы всегда
  собиралось одно и то же.
- **Четыре ревизии `logos-delivery`, найденные 2026-12-25** (должна быть одна):
  - `991d9dff` — закреплена во flake `logos-chat` `25f062a`, т. е. «правильная»
    для нашего `libchat`;
  - `0f2188c` — с неё сгенерированы Rust-биндинги `a5b374b`
    (`LOGOS_DELIVERY_REV`);
  - `686d3b` (`v0.41.0`) — библиотека, на которой реально шли все прогоны: взята
    из официального `delivery_module`;
  - `bf27daa` — `master`, исходники которого читались при разборе `Edge`.
  Правильная пара `991d9dff` + `25f062a` собирается средой
  `stauri-logos-chat/env/`.
- **Nix / flake / `flake.lock`** — система воспроизводимой сборки: flake
  описывает сборку, lock фиксирует все входы до хэша.
- **Бинарный кэш** (`cache.nix.logos.co`) — готовые сборки; при изменённых
  параметрах (например, уровне логов) часть собирается локально.
- **Офлайн-сборка** — сначала скачать все входы, потом собирать без сети;
  доказывает, что ничего не подтягивается тайком.
- **Nim / nimble / nimbledeps** — язык `logos-delivery`, его менеджер пакетов и
  каталог закреплённых зависимостей.
- **Сборочный манифест** — файл, где записано, из чего собран каждый
  артефакт (ревизии, хэши, уровень логов, строка версии).
- **Среда сборки `stauri-logos-chat/env/`** — flake с закреплёнными
  `logos-chat`, `logos-delivery`, `nixpkgs`, `rust-overlay`.
  `scripts/env-fetch.sh` скачивает все входы, `scripts/env-build.sh` собирает
  офлайн в `env/out/<сборка>/` (`manifest.json`, `env.sh`).
- **Сборки `reference` / `trace` / `edge`** — библиотека как в `logos-chat`
  (`FATAL`); она же с `TRACE` и патчами `logos-delivery`; то же плюс патч
  `logos-chat` (`mode`, `data_dir`) и feature `p2p-mode` в `probe-rs`.
- **Патчи `env/patches/logos-delivery/`, `env/patches/logos-chat/`** —
  локальные изменения, применяемые при сборке; их имена и sha256 попадают в
  манифест. `0001-logos-test-preset-current-fleet.patch` — актуальный preset.
- **IPv4-докачка (`env-ipv4-prefetch.py`)** — обход сломанного IPv6 до
  Fastly: исходники качаются `curl -4`, проверяются по sha256 и
  добавляются в store как fixed-output.
- **`events.jsonl`** — все события `probe-rs` прогона, по одному JSON в
  строке с отметкой времени `at`; рядом `build-manifest.json`.
- **Матрица (`scripts/matrix.py`)** — набор конфигураций `roundtrip`
  (`core-core`, `edge-core-p0`, `edge-edge-p0`, `edge-edge-p3` и т. д.), по
  несколько прогонов с чистым состоянием; итоги — `results.jsonl` и
  `summary.txt`, логи — `trial-<n>/{alice,bob}/`. Строка `TIMING` в выводе —
  секунды на шаги (`ready_s`, `invite_s`, `hello_s`, `reply_s`); в заголовке
  прогона — `network` (TUN-интерфейсы и устройство маршрута до entry-узла).
