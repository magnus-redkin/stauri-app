# Текущие задачи Stauri

Рабочий список на русском. Обновлён: 2026-12-24.

## Сейчас

- [ ] Переход на Logos, chat-first (см. `docs/ru/logos_migration.md`):
  - [ ] Проверить в `stauri-logos-chat` совместимость с Basecamp/Chat,
        возврат `history_only`-чата приглашением от живого участника,
        длительную стабильность.
  - [ ] Создать тестовое приложение `logos-delivery` (доставка сообщений).
  - [x] План: четыре формата (RSS, Status, Logos, Stauri), основной — Logos;
        канал = группа Logos, 1:1 = direct-канал, сообщество = группа каналов.
  - [ ] Rust-зонд в `stauri-logos-chat` на `logos_chat::open` (без
        logoscore): совместимость с Basecamp, сохранение бесед/адреса после
        перезапуска, замер RSS/CPU, облегчённый режим узла.
  - [ ] Кросс-сборка `liblogosdelivery` + Rust под Android arm64 (запуск на
        устройстве), затем iOS на GitHub Actions; RLN на мобильных.
  - [ ] Первый этап: Чаты и Каналы как в Logos — доменная модель, адаптер
        `logos-chat-module`, старый `status-go` отдельным модулем
        (нормализация), UI как в Basecamp Chat.
  - [ ] Тесты первого этапа: unit/component нормализации, интеграция через
        адаптер, agent-desktop Stauri ↔ Logos Basecamp (1:1 и группа).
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
