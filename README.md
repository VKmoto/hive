# Рой (roy)

Офлайн-ориентированный mesh-мессенджер для групп до 50 участников.

- **Платформа:** Android first (minSdk 26); iOS — позднее, без ухудшения Android-версии.
- **Ядро:** Rust (кросс-компиляция через rust-android-gradle, C-ABI через uniffi 0.33 proc-macros).
- **Клиент:** Kotlin + Jetpack Compose.
- **Режим:** гибридный mesh (BLE + Wi-Fi Direct, опционально Wi-Fi Aware) + опциональный интернет-релей; постоянный сервер не требуется.
- **Спецификация:** [docs/spec-v2.1.md](docs/spec-v2.1.md) — v2.6 (v2.3 + патч v2.4 «конвейер плагинов» + патч v2.6 «решения этапа 1 + BYO GitHub»), финальная версия к передаче в разработку.
- **Репозиторий:** [github.com/VKmoto/hive](https://github.com/VKmoto/hive).

## Структура репозитория

| Путь | Назначение |
|---|---|
| `docs/spec-v2.1.md` | Спецификация v2.1 (итоговая) |
| `core/` | Rust-ядро: маршрутизация, store-and-forward, очереди, криптография, игровой API; uniffi-экспорт для Kotlin |
| `android/` | Kotlin-клиент Android (UI, транспорты, разрешения, игровой фронтенд, менеджер плагинов) |
| `.github/workflows/ci.yml` | CI: проверка ядра (fmt/clippy/тесты) и сборка APK |
| `AGENTS.md` | Правила работы: язык, i18n, чистый код, развилки |
| `docs/ARCHITECTURE.md` | Текущая архитектура и дорожная карта |

## Сборка

Все тяжёлые сборки выполняются в GitHub Actions: ноутбук слабый, локально только git и правки файлов.

Push в `main` или pull request запускает workflow **CI**:

- `core` — `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` для Rust-ядра;
- `android` — Rust toolchain с Android targets → `gradle assembleDebug` → проверка `libroy_core.so` в APK; артефакт `roy-debug-apk`;
- `android-release` — подписанный release-APK (только не-PR).

Локально не требуется ни Rust, ни Gradle, ни Android SDK.

## Статус

Этап 1 — логика ядра + интеграция с Kotlin. Этапы разработки — раздел 11 спецификации v2.1:

- [x] Спецификация v2.6 зафиксирована (v2.3 + патч v2.4 «конвейер плагинов» + патч v2.6 «решения этапа 1 + BYO GitHub»)
- [x] Структура репозитория, CI, Git
- [x] Rust-ядро: контракты данных, очередь store-and-forward, дедупликация, маршрутизация
- [x] Интеграция ядра с Kotlin: uniffi proc-macros, rust-android-gradle, генерация биндингов при сборке, smoke-тест в UI
- [x] Экспорт ядра в Kotlin: маршрутизация (`route`), группы (`Group`, `JoinResult`, `GroupInvite`, `KeyRotation`), дедупликация (`Dedup`), очередь (`Outbox`)
- [x] Wire-формат для `Message`: `encode_message`/`decode_message` (compact binary, little-endian, строгая валидация)
- [x] BLE-транспорт: `RoyBleProfile`, `BleFraming` (кадрирование под MTU), `BleTransport` (advertising + GATT-сервер + клиент)
- [x] QR-генерация для входа в группу: `create_invite` + `generate_invite_qr` (матрица модулей, `QrMatrix`)
- [x] Локальное хранилище сообщений: `Storage` (SQLite/rusqlite bundled, история чатов, `Direction`/`StoredMessage`/`ChatSummary`)
- [x] UI чата: список чатов (`list_chats`/`ChatsScreen`) и экран чата (`ChatScreen`) с навигацией
- [x] Создание группы: экран `CreateGroupScreen` (название + пароль) и QR-рендер матрицы на Canvas (`QrCodeView`)
- [x] Связка BLE-транспорта с чатом: отправка через `PersistentOutbox` (персистентная store-and-forward в SQLite, spec §5.1.1) + `Dedup` (дедупликация, spec §5.2.1) + `transport.send`; drop_oldest с явным уведомлением в UI
- [x] Вход по QR: `JoinGroupScreen` (CameraX + ZXing-декодер, парсинг JSON-приглашения, ввод пароля)
- [ ] Этап 1 (MVP) продолжение: синхронизация состояния группы между устройствами (этап 2 — криптография)
- [ ] Этапы 2–9: медиа, гибрид/gateway, видео, LLM-бот, игровой API, плагины игр, игровой LLM-бот, iOS
- [ ] Этап 10: DPI-устойчивость интернет-канала (spec §14)
- [ ] Этапы 11–14: орфография, гео-каналы, транскрибация, AI-диспетчер шума (spec §15)

## Ближайшие шаги

1. ~~Подключить Rust-ядро к клиенту: uniffi-биндинги + cargo-ndk (C-ABI), Gradle-плагин для сборки `.so`.~~ **Готово**: uniffi 0.33 proc-macros + rust-android-gradle 0.10.0, биндинги генерируются при сборке, smoke-тест в UI.
2. ~~Экспортировать маршрутизацию, группы и дедупликацию в Kotlin.~~ **Готово**: `route()`, `Group`/`JoinError`/`GroupInvite`/`KeyRotation`, `Dedup` — всё доступно клиенту через uniffi.
3. ~~Реализовать BLE-транспорт и wire-формат для `Message`.~~ **Готово**: `encode_message`/`decode_message` + `RoyBleProfile`/`BleFraming`/`BleTransport` (advertising через `BluetoothLeAdvertiser`, GATT-сервер + клиент).
4. ~~UI чата: список чатов, отправка/получение сообщений (spec §11).~~ **Готово**: `list_chats`/`ChatsScreen` + `ChatScreen` с навигацией список↔чат.
5. ~~Создание группы: экран + QR-рендер на Canvas.~~ **Готово**: `CreateGroupScreen` + `QrCodeView` (Canvas, без PNG).
6. Вход по QR + паролю (CameraX + свой декодер), связка транспорта с хранилищем.

## Пакетные имена

- Android applicationId: `com.hive.messenger` (см. `android/app/build.gradle.kts`).

## Лицензия

Проект распространяется под лицензией **Apache License 2.0** — см. файл [LICENSE](LICENSE).
