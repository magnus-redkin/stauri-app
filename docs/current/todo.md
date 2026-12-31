# Текущие задачи Stauri

Рабочий список на русском. Обновлён: 2026-12-29.

## Сейчас

- [ ] Переход на Logos, chat-first (см. `docs/ru/logos_migration.md`):
  - [ ] Проверить в `stauri-logos-chat` возврат `history_only`-чата
        приглашением от живого участника, длительную стабильность.
  - [ ] Создать тестовое приложение `logos-delivery` (доставка сообщений).
  - [x] План: четыре формата (RSS, Status, Logos, Stauri), основной — Logos;
        канал = группа Logos, 1:1 = direct-канал, сообщество = группа каналов.
  - [x] Rust-зонд в `stauri-logos-chat` на `logos_chat::open` (без
        logoscore): 1:1 и группа проходят; ~98 МБ RSS на процесс вместо
        ~415 МБ; адрес переживает перезапуск, беседы остаются `history_only`;
        узел работает в `Core` (Edge недоступен через `P2pConfig`) и пишет
        `data/messaging.db` в cwd.
  - [x] Совместимость встроенного клиента с Basecamp/Chat (2026-12-24):
        `probe_compat.py` — встроенный `probe-rs` ↔ официальный
        `chat_module` 0.4.1; 1:1 и группа в обе стороны проходят на
        `logos.dev` и `logos.test`. Сеть devnet нестабильна у обоих узлов
        (`relayCount`→0, `Unable to send within the delivery window`), в
        пробнике повторы; отложенный коммит `GroupV3` в `libchat` фактически
        одноразовый — в список правок upstream.
  - [x] Пункт 2 (2026-12-24): в `probe-rs` своё хранение в `app.db` —
        сообщения через `message-store` из ревизии `logos-chat` `25f062a`
        (направление, отправитель, `message_id`, `delivered`), беседы в
        таблице `app_conversations` (класс, протокол, название/описание
        группы, участники, `live`). `probe_rs.py persist`: после перезапуска
        `libchat` теряет созданную direct-беседу и группу `GroupV3`,
        сохранённые сообщения и метаданные читаются без изменений. Когда
        `logos-chat` починит персистентность, слой поправим.
  - [ ] Пункт 3: `embedded-logos-delivery` (`Edge` и каталог данных для
        `P2pConfig`). Разобрано (2026-12-25): `data_dir` работает; `Edge`
        находит сервисных пиров через `/logos/delivery` (12–19 за 2–7 с) и
        проходит `Edge ↔ Core`; `Edge ↔ Edge` мешают окно ~1 с после новой
        filter-подписки (debounce `edgeFilterSubLoop` + backfill `Online`)
        и ненадёжная отправка без relay (mix lightpush 5 с, недоступные
        lightpush-пиры, окно 15 с). PR с `mode`/`data_dir` пока не
        предлагать, пока `Edge` не исправлен в `logos-delivery`; `data_dir`
        можно отдельно. Патч — `stauri-logos-chat/env/patches/logos-chat/`.
        Среда сборки `stauri-logos-chat/env/` (`reference|trace|edge`,
        точная `0.39.1`): preset `logos.test` в `0.39.1` устарел (патч
        `0001`). Матрица без VPN (`scripts/matrix.py`, по 10): `Core ↔
        Core` 10/10; `Edge ↔ Core` p0 1/10; `Edge ↔ Edge` p0 3/10, p3
        10/10; `0.41.0` 4/10 при p0 и p3. Отправка `0.39.1` без VPN без
        ошибок (40 отправок), на `0.41.0` 9/20 с `Failed to send message`.
        Патч `0002` (догон темы при подписке) проверен матрицей: `Core ↔
        Core` 10/10; `Edge ↔ Core` p0 10/10 (hello 0.97–6.75 с); `Edge ↔
        Edge` p0 10/10 (hello 0.77–2.45 с); `Edge ↔ Edge` p3 10/10; во всех
        прогонах `Edge` есть восстановленные `source=history`. `0.41.0` не
        патчен (другой механизм). Отправлено в `logos-delivery`: issue
        https://github.com/logos-messaging/logos-delivery/issues/5051 и PR
        https://github.com/logos-messaging/logos-delivery/pull/5052
        (патч `0002` против `release/v0.39.2`; в `master` другая модель
        backfill — `TopicRecord`, там нужна отдельная адаптация, частично
        её закрывает #4848). Следующее: PR в `logos-chat` (`mode`/`data_dir`).
  - [ ] Кросс-сборка `liblogosdelivery` + Rust под Android arm64 (запуск на
        устройстве), затем iOS на GitHub Actions; RLN на мобильных.
  - [ ] Первый этап: 1:1 и каналы в Status и Logos прозрачно для
        пользователя — модуль ядра Messaging (`chat/`: доменная модель,
        адаптер Status поверх `status-go`, адаптер Logos на встроенном
        `logos-chat`), один список бесед, формат выбирает адаптер. Ролей,
        BLP и спец-режима в Messaging нет. `status-go` остаётся параллельно.
        Сделано (2026-12-29): `src-tauri/src/chat/` — доменная модель
        `Channel`/`Message` (backend, direct/group, live/history_only,
        delivered/from_self) и адаптер Status `chat/status.rs`: нормализация
        `wakuext_chats` и `wakuext_chatMessages` (сравнение ключей по X,
        outgoingStatus; вызовы backend с таймаутом), команды
        `messaging_channels`/`messaging_messages`, unit-тесты.
        Сделано (2026-12-29): адаптер Logos `chat/logos.rs` + `chat/logos_store.rs`
        (встроенный `logos-chat` ревизии `25f062a` через `logos_chat::open`,
        `DbKey` из пароля профиля Argon2id, `app.db` через `message-store`,
        события в `chat-changed`, классы бесед, маппинг в `Channel`/`Message`,
        команды `logos_open/close/status`, `logos_send_message`,
        `logos_create_direct/group`, `logos_add_members`; клиент открывается
        после входа и закрывается при выходе/смене сети; в CI —
        заглушка `liblogosdelivery.so`).
        Сделано (2026-12-29): перевод UI бесед на модель — `src/lib/chat/api.ts`
        (граница `messaging_*`/`logos_*`) и `view.ts` (доменные `Channel`/
        `Message` → строки `ChatItem` и форма ленты), `ChatItem.backend`,
        Logos-каналы в списке `chatsStore` (превью и время последнего
        сообщения), выбор/удаление из списка для Logos, событие `chat-changed`
        → сигнал ленты и перезагрузка списка, `ChatMain` грузит и отправляет
        через адаптер беседы.
        Сделано (2026-12-29): доменные команды записи — `messaging_send`
        (отправка/комментарий в канал любого формата, возвращает `Message`),
        `messaging_create_direct` (формат по адресу: 64 hex без `0x` — Logos
        direct, ключ Status — заявка контакту; ключ Status переводится в
        multibase `zQ3…` в Rust), `messaging_create_group` (группа Logos с
        именем, описанием и участниками), `messaging_create_status_channel`
        (канал AKK: сообщество с одним `general`, вид `news/request/issues` и
        префикс описания — в адаптере Status), `messaging_add_members` (только
        Logos). Команды `logos_send_message`/`logos_create_direct/group`/
        `logos_add_members` заменены доменными. UI: отправка и пересылка в
        `ChatMain` идут через `messaging_send`, контакт-запросы и приглашение
        по адресу Logos (вставка 64 hex) — через `messaging_create_direct`,
        форма канала выбирает формат (Logos по умолчанию при открытом клиенте,
        Status — для совместимости со Status Desktop), в панели «Мой адрес»
        показан адрес Logos, в меню Logos-группы — «Добавить участников».
        Приёмка с Basecamp (2026-12-29, agent-desktop, изолированные профили,
        logos.test, Basecamp v0.4.2 через distrobox): Stauri → Basecamp 1:1 —
        из Stauri по адресу Basecamp создаётся DirectV1, сообщение
        «hello from Stauri direct…» видно в Basecamp (statictext); 1:1 из
        Basecamp по адресу Stauri создаётся, но ответ Basecamp → Stauri не
        доставляется: 4 отправки подряд упали `NotPropagated: Unable to send
        within the delivery window` (исходящие официального chat_module на
        logos.test; входящие от Stauri при этом доходят). Канал Logos из UI
        Stauri: группа GroupV3 с участником Basecamp создаётся, `add_member`
        асинхронный (commit merged через ~2 мин, до этого `groupv3.add_member:
        no members to add`), приглашение Basecamp обрабатывает
        (`Process V3 WelcomeMessage`), группа видна в Basecamp
        (`Group Interop Group 20261229, 1 unread`); сообщение, отправленное до
        commit, новый участник не получил, следующее — видно. Найдено и
        исправлено по ходу: (1) на свежем профиле и при перезапуске ноды
        `startLogos` пропускался из-за раннего `return` после
        `restartNodeForProviders`; (2) `logos_open` падал `start blocks the
        calling thread: call it outside a tokio runtime` — `spawn_blocking`
        сохраняет контекст tokio, клиент открывается/закрывается на отдельном
        OS-потоке. Ограничения Basecamp: при перезапуске `chat_ui_backend`
        иногда получает `token not recognized` от `chat_module`; RLN-кошелёк
        старого профиля не успевает синхронизироваться за окно старта delivery
        (`rln_lez_module … get_registry_bounds`), помогает сброс
        `module_data/rln_lez_module`; беседа после перезапуска помечается
        «from a previous session». Сделано (2026-12-29): preset `logos.dev` в
        `logos-delivery` 0.39.1 тоже устарел (как `logos.test` до `0001`);
        в `stauri-logos-chat` добавлен патч
        `0003-logos-dev-preset-current-fleet.patch` (актуальные `mixnodes`,
        `kadBootstrapNodes`, `entryNodes` из ночного `logos-delivery`,
        2026-12-22), `trace`-библиотека пересобрана, `probe-rs roundtrip`
        на `logos.dev` проходит. Приёмка на `logos.dev` (Basecamp 0.4.2 с
        `LOGOS_CHAT_DELIVERY_PRESET=logos.dev`, Stauri с
        `STAURI_LOGOS_PRESET=logos.dev`, изолированные профили) пройдена в
        обе стороны: 1:1 `16c06d9e…` — Stauri → Basecamp видно в окне
        Basecamp, ответ Basecamp → Stauri дошёл (`app.db` direction=1,
        OCR); группа GroupV3 `cf70c29c…` — Welcome в Basecamp через ~2 мин,
        сообщения в обе стороны видны (OCR Stauri). Повторы отправки не
        понадобились. Ограничение: встроенный транспорт шлёт
        `DeliveryReport` с `delivery_info: None` при ошибке узла, но
        `logos-chat` его игнорирует — события о неудачной отправке
        приложению нет, поэтому автоматический повтор в Stauri требует
        доработки `logos-chat` (просить событие/ошибку отправки в
        upstream); пока только ручные повторы. Сделано (2026-12-31):
        правки и удаление сообщений Status через доменные команды —
        `messaging_edit_message` (`wakuext_editMessage`, id в `0x`-hex,
        возвращает `Message` с `edited`) и `messaging_delete_message`
        (`wakuext_deleteMessageAndSend` для всех / `wakuext_deleteMessageForMeAndSync`
        для себя); в доменной модели `Message.edited` (по `editedAt` —
        Lamport clock status-go), `messageToView` даёт `editedAt`; `ChatMain`
        правит/удаляет через `$lib/chat/api` (`editMessage`, `deleteMessage`),
        для Logos-сообщений пункты Edit/Delete в меню скрыты (у формата нет
        правки/удаления, команды для Logos-канала отвечают `Config`-ошибкой).
        Дальше — транспорт Notes в Logos.
  - [x] Notes — постоянный модуль ядра наравне с Messaging и Wallet (2026-12-29):
        статус-транспорт в ядре — `notes_sync.rs` с командами `notes_list`,
        `notes_put`, `notes_remove`, `notes_refresh`, `notes_transport_command`,
        событием `notes-changed` и наблюдателем сигналов `messages.new`; полная
        пагинация истории по курсору; родная секция UI (`NotesLeft`/`NotesMain`,
        пункт Notes в навигации); плагин `stauri-dapp-notes` и host-функции
        `notes_*`/`note_export` выведены; хранилище по сессии, формат v2.
        Транспорт Logos (2026-12-31): проверено — Logos-идентичность в
        `logos-chat` на каждую установку своя (`IdentityMode::LoadOrCreate`,
        случайный аккаунт в `chat.db`, импорта из сида профиля в API нет),
        поэтому два устройства одного профиля имеют разные Logos-адреса и
        топик от ключа профиля невозможен; выбран вариант «отдельная группа
        Notes». Реализовано: `notes_logos.rs` — группа Logos «Notes» с
        меткой в описании `stauri-notes:v1` (`GROUP_NAME`/`GROUP_MARKER`),
        создаётся по требованию, записи — те же JSON `NoteRecord`; `pull`
        читает оба транспорта и сливает по `(id, lamport, device)`, `flush`
        пишет в активный (Logos при открытом клиенте) с откатом на Status
        при отказе; `chat-changed` от адаптера Logos будит pull, а смена
        состава группы заново ставит в outbox весь журнал (`requeue_all`),
        чтобы новое устройство получило историю (MLS даёт новому участнику
        только сообщения после входа); группа скрыта из списка чатов
        (`messaging_channels`); команда `notes_logos_add_device` и панель
        «Устройства» в NotesLeft (свой адрес Logos, копирование, добавление
        адреса другого устройства). Осталось: приёмка на двух устройствах
        (второе устройство — тот же профиль на другом data-каталоге, адрес
        добавляется в группу; учесть, что libchat в закреплённой ревизии не
        сохраняет созданную GroupV3 после перезапуска — чтение из `app.db`
        работает, отправка после рестарта уходит через Status).
  - [ ] Тесты первого этапа: unit/component нормализации и merge заметок,
        интеграция через адаптер, agent-desktop Stauri ↔ Logos Basecamp
        (1:1, группа, Notes на двух экземплярах).
- [ ] Потом: двусторонние TG/Discord/WhatsApp (плагины), PR в Logos.
- [ ] Потом: спец-режим Stauri (роли, мандатные метки, журнал) — только для
      специальных каналов.
- [ ] Релизный workflow: обязательная ревизия перед релизом, английский
      `CHANGELOG.md`, `CLAUDE.md` и skills.
- [x] Проверить десктопный smoke-тест через `agent-desktop` на реальном окне
      Stauri (`tests/interop/run.sh stauri-entry` — проходит).
- [x] Автоматический interop-тест 1:1 с официальным Status Desktop
      (`tests/interop/run.sh status-desktop-1to1`, профиль `-d=interop`;
      проходят оба направления, проверено 2026-12-24).
- [ ] Interop-тест каналов с официальным Status Desktop: создать канал,
      написать сообщение в канал (следующий шаг после 1:1).
- [ ] Прогнать interop-playbook `status-desktop-chat` со Stauri и официальным
      Status Desktop (вручную, перед релизом).
- [ ] После появления адаптера `logos-chat-module` — playbook
      `logos-basecamp-chat`.

## Дальше

- [ ] Кошелёк и Nomos в Logos: балансы и история, затем подпись.
- [ ] Хранилище Codex для каналов: нужен ли и какова стоимость истории.
- [ ] iOS- и macOS-сборки.
- [ ] Покупка крипты за фиат (сейчас заглушка).
- [ ] История транзакций, NFT.

## Сделано недавно

- [x] План перехода на Logos и тестовое приложение `stauri-logos-chat`
      (зонд `logos-chat-module`: roundtrip, group, restart, resources).
- [x] Обязательная ревизия кода перед релизом и релизные скрипты-проверки.
- [x] Skills: `project-docs`, `code-review`, `release`, `testing`,
      `desktop-e2e`.
