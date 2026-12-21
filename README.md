# Рой (roy)

Офлайн-ориентированный mesh-мессенджер для групп до 50 участников.

- **Платформа:** Android first (minSdk 26); iOS — позднее, без ухудшения Android-версии.
- **Ядро:** Rust (кросс-компиляция через cargo-ndk, C-ABI через uniffi).
- **Клиент:** Kotlin + Jetpack Compose.
- **Режим:** гибридный mesh (BLE + Wi-Fi Direct, опционально Wi-Fi Aware) + опциональный интернет-релей; постоянный сервер не требуется.
- **Спецификация:** [docs/spec-v2.1.md](docs/spec-v2.1.md) — v2.1, финальная версия к передаче в разработку.
- **Репозиторий:** [github.com/VKmoto/hive](https://github.com/VKmoto/hive).

## Структура репозитория

| Путь | Назначение |
|---|---|
| `docs/spec-v2.1.md` | Спецификация v2.1 (итоговая) |
| `core/` | Rust-ядро: маршрутизация, store-and-forward, очереди, криптография, игровой API |
| `android/` | Kotlin-клиент Android (UI, транспорты, разрешения, игровой фронтенд, менеджер плагинов) |
| `.github/workflows/ci.yml` | CI: проверка ядра (fmt/clippy/тесты) и сборка APK |
| `AGENTS.md` | Правила работы: язык, i18n, чистый код, развилки |
| `docs/ARCHITECTURE.md` | Текущая архитектура и дорожная карта |

## Сборка

Все тяжёлые сборки выполняются в GitHub Actions: ноутбук слабый, локально только git и правки файлов.

Push в `main` или pull request запускает workflow **CI**:

- `core-rust` — `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` для Rust-ядра;
- `android` — сборка debug-APK; артефакт `roy-debug-apk` скачивается со страницы запуска workflow.

Локально не требуется ни Rust, ни Gradle, ни Android SDK.

## Статус

Этап 0 — скелет проекта. Этапы разработки — раздел 11 спецификации v2.1:

- [x] Спецификация v2.1 зафиксирована
- [x] Структура репозитория, CI, Git
- [ ] Этап 1 (MVP): Rust-ядро + Kotlin UI; текст/голос через BLE; группы до 50; QR + пароль + эпоха; общий чат и DM
- [ ] Этапы 2–9: медиа, гибрид/gateway, видео, LLM-бот, игровой API, плагины игр, игровой LLM-бот, iOS

## Ближайшие шаги

1. Подключить Rust-ядро к клиенту: uniffi-биндинги + cargo-ndk (C-ABI), Gradle-плагин для сборки `.so`.
2. Реализовать MVP-ядро: контракты сообщений, приоритетов (раздел 4), ограничений очереди (раздел 5.1) и ротации ключей группы (раздел 3) уже заложены в `core/`.
3. BLE-транспорт и store-and-forward в `core/`.

## Пакетные имена

- Android applicationId: `roy.messenger` — placeholder, меняется в `android/app/build.gradle.kts`.