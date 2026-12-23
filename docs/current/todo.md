# Текущие задачи Stauri

Рабочий список на русском. Обновлён: 2026-12-24.

## Сейчас

- [ ] Переход на Logos, chat-first (см. `docs/ru/logos_migration.md`):
  - [ ] Проверить в `stauri-logos-chat` совместимость с Basecamp/Chat,
        возврат `history_only`-чата приглашением от живого участника,
        длительную стабильность.
  - [ ] Создать тестовое приложение `logos-delivery` (доставка сообщений).
  - [ ] Доменная модель: чаты первичны, сообщества — агрегаты, каналы —
        вещательные чаты; адаптеры `status-go` и `logos-chat-module` за
        одной границей.
- [ ] Роли и каналы поверх chat-first.
- [ ] Мандатный доступ (Bell–LaPadula): явное рассекречивание сообщения
      человеком с допуском, действия — в общем журнале (после ролей).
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
