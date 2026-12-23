# Выпуск релиза Stauri

Релиз разбит на скрипты, каждый проверяет свои предусловия. Ничего не
отправляется на сервер до последнего шага, а ключи подписи остаются на
машине разработчика.

## 0. Changelog и версии

```bash
./scripts/release-changelog.sh 0.5.9
```

Скрипт группирует Conventional Commits с прошлого тега `v*` в английские
разделы `CHANGELOG.md`. Проверьте diff и закоммитьте его вместе с подъёмом
версии во всех четырёх файлах:

- `package.json`
- `src-tauri/tauri.conf.json`
- `src-tauri/Cargo.toml`
- `src-tauri/metainfo/com.magnus.stauri-app.appdata.xml`

## 1. Обязательная ревизия кода

До создания тега релиз должен быть отревьюен, а результат записан в
`docs/reviews/v<VERSION>.md` (шаблон: `docs/reviews/TEMPLATE.md`).

Запись содержит:

- `Version:` — версия релиза;
- `Reviewed-commit:` — полный SHA отревьюенного коммита;
- `Verdict:` — `approved`, `approved with notes` или `rejected`;
- объём, выполненные проверки, замечания по ядру безопасности и найденные
  проблемы с их решением.

Между `Reviewed-commit` и `HEAD` могут меняться только файлы в
`docs/reviews/`; любое изменение кода или документации после ревизии требует
новой ревизии.

`scripts/release-review-check.sh VERSION` проверяет запись. Её вызывают
`scripts/release-create.sh` и `scripts/release-publish.sh`, поэтому
отсутствующая или отклонённая ревизия блокирует релиз.

## 2. Тег и draft

```bash
./scripts/release-create.sh 0.5.9 --check
./scripts/release-create.sh 0.5.9
```

Проверяет чистое дерево, совпадение версий, секцию changelog, отсутствие
тега и релиза, доступ к GitHub CLI и запись о ревизии. Создаёт локальный
аннотированный тег `v<VERSION>` и черновик релиза на GitHub; тег не
отправляется.

## 3. Ассеты

Linux AppImage:

```bash
./scripts/release-linux.sh 0.5.9 --check
./scripts/release-linux.sh 0.5.9
```

Собирает AppImage, `.sha256`, `.sig` и `latest.json` и загружает их в
черновик. Нужны ключ и пароль подписи Tauri (окружение или `secret-tool`) и
настоящие `libstatus.so` / `libsds.so` в `src-tauri/binaries/`.

Android APK:

```bash
./scripts/release-android.sh 0.5.9 --check
./scripts/release-android.sh 0.5.9
```

Нужны релизный keystore и его пароль из связки ключей.

Windows:

```powershell
powershell -File scripts/release-windows.ps1 -Version 0.5.9
```

Установщик собирается на Windows. Подпись и манифест обновлений делаются на
Linux:

```bash
./scripts/release-windows-assets.sh 0.5.9 --installer PATH
```

## 4. Публикация

```bash
./scripts/release-publish.sh 0.5.9            # только проверки
./scripts/release-publish.sh 0.5.9 --publish  # отправить тег и снять draft
```

Проверка сверяет ассеты черновика (AppImage, `.sha256`, `.sig`,
`latest.json` с `windows-x86_64`, APK, установщик Windows и его `.sig`),
запись о ревизии, соответствие тега и HEAD, чистое дерево. С `--publish` тег
отправляется без force, а черновик становится видимым.
`RELEASE_ALLOW_MISSING_WINDOWS=1` превращает отсутствие Windows-ассетов в
предупреждение для намеренного релиза Linux+Android.

## Секреты

Ключи подписи, keystore, пароли и `latest.json` никогда не коммитятся.
Сборка и подпись релизов не выполняются в CI.
