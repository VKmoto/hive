# Архитектура «Рой» (hive)

Актуальное состояние проекта. Источник истины по требованиям — [Спецификация v2.1](spec-v2.1.md).
Правила работы — [AGENTS.md](../AGENTS.md).

Статус: **этап 0 — скелет** (см. дорожную карту в разделе 5).

## 1. Общая схема

```
┌────────────────────────── Android (Kotlin + Compose) ──────────────────────────┐
│ UI (Compose) · оркестрация транспортов · разрешения · настройки                │
│ игровой фронтенд · менеджер плагинов (APK, DexClassLoader)                     │
│                             │ headless-API движка (spec §8)                    │
│                     Rust-ядро roy-core (.so через cargo-ndk + uniffi)          │
└───────────────────────────────┬───────────────────────────────────────────────┘
                                │
        BLE · Wi-Fi Direct · Wi-Fi Aware · интернет-релей (gateway) · LLM-бот
```

- **Rust-ядро** (`core/`): маршрутизация, store-and-forward, очередь сообщений, криптография, API для клиента.
- **Kotlin-клиент** (`android/`): UI, транспорты, разрешения, настройки, игровой фронтенд, менеджер плагинов.
- **Gateway** — динамическая роль любого участника с интернетом; **LLM-бот** — опциональный серверный участник.
- Постоянный сервер не требуется (spec §1.1–1.2).

## 2. Rust-ядро `core/`

Пакет `roy-core`, edition 2021. Зависимости: serde, serde_json, thiserror, tokio.

Реализовано (этап 0):

- `src/types.rs` — контракты данных спецификации:
  - `MessageType` — все типы сообщений из spec §4.1 (контентные, служебные, игровые) с методом `default_priority()`;
  - `Priority` — High/Bulk (spec §4.2): bulk не занимает эфир, пока есть непереданные high;
  - `limits` — константы: очередь 500 сообщений / 2 МиБ / 50 на получателя / TTL 7 дней (spec §5.1), TTL релея 72 ч (spec §5.3), группа ≤50 (spec §3), видео ≤1 мин / ≤50 МБ (spec §4.3);
  - `ForwardedFrom` — метаданные межгрупповой пересылки (spec §4.4);
  - псевдонимы `PeerId`, `GroupId`, `MessageId` (единый peer_id для mesh и релея, spec §2.3).
- Юнит-тесты: соответствие констант и приоритетов спецификации; сериализация `MessageType` с полем `type` (требование spec §8).

Планируется (этапы 1–4): controlled-flooding с TTL и дедупликацией, store-and-forward очередь с drop_oldest и уведомлением, криптография (AES-GCM / ChaCha20-Poly1305), хранилище (SQLite), BLE/Wi-Fi Direct транспорты, gateway, публичный релей, uniffi-биндинги для клиента.

## 3. Android-клиент `android/`

- Стек: Kotlin 2.0.21, Jetpack Compose (BOM 2024.11), AGP 8.7.2, Gradle 8.9 (устанавливается CI-экшеном, wrapper в репозитории не нужен), JVM target 17.
- `minSdk 26`, `targetSdk 35`, `compileSdk 35` (spec §10).
- `applicationId = roy.messenger` — временный placeholder, будет согласован с пользователем.
- `AndroidManifest.xml`: права BLE (Android 12+ `BLUETOOTH_SCAN`/`BLUETOOTH_CONNECT` и legacy до API 30), Wi-Fi Direct/Aware (`NEARBY_WIFI_DEVICES` с `neverForLocation`), INTERNET. Транспорты объявлены `<uses-feature required="false">` — fallback на BLE (spec §10).
- `MainActivity` + `RoyHome` — экран-заглушка этапа 0.
- **i18n**: строки в `res/values/strings.xml` (английский, по умолчанию) и `res/values-ru/strings.xml` (русский). Захардкоженные строки в коде запрещены — все тексты только через ресурсы. Правила — AGENTS.md §2.

## 4. CI (GitHub Actions)

Весь запуск только в CI; локально — только git (AGENTS.md).

Workflow `CI` (`.github/workflows/ci.yml`), срабатывает на push в `main`, pull request и вручную:

| Джоб | Что делает |
|---|---|
| Rust core | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| Android debug APK | `gradle assembleDebug`; артефакт `roy-debug-apk` |

Android SDK присутствует в образах ubuntu-latest runner'ов; Gradle устанавливается экшеном `gradle/actions/setup-gradle`. Кэш Rust — `Swatinem/rust-cache`.

## 5. Дорожная карта (spec §11)

- [x] Этап 0 — скелет: спецификация, структура репозитория, CI, контракты ядра, i18n-фундамент
- [ ] Этап 1 (MVP): Rust-ядро + Kotlin UI; текст/голос через BLE; группы до 50; QR + пароль + эпоха; общий чат и DM
- [ ] Этап 2 — медиа: фото/файлы через Wi-Fi Direct; bulk-очередь; приоритеты
- [ ] Этап 3 — гибрид: динамический gateway; публичный релей (TTL 72 ч); связь с удалёнными; отмена видео без Wi-Fi Direct/gateway
- [ ] Этап 4 — видео ≤1 мин / ≤50 МБ через Wi-Fi Direct или релей
- [ ] Этап 5 — LLM-бот: ключ пользователя, область видимости, ответ только на прямое обращение
- [ ] Этап 6 — игровой headless-API: send/onMessage/getHistory/sendDM/onPeerState
- [ ] Этап 7 — плагины игр: APK, DexClassLoader, подпись, UI в контейнере хоста, передача APK через mesh
- [ ] Этап 8 — игровой LLM-бот: game_state/game_move, MCP-инструменты, fallback, кэширование
- [ ] Этап 9 — iOS: переиспользование Rust-ядра, Swift-клиент

## 6. Открытые вопросы

- Связка ядро ↔ клиент: uniffi (UDL) + cargo-ndk, генерация Kotlin-биндингов в CI — подход по spec §2.2; требует настройки Gradle/CI и подтверждения порядка работ.
- Итоговые package/applicationId (`roy.messenger` — временный).
- Версии экшенов и инструментов фиксируются в CI и обновляются осознанно (deprecation-предупреждения отслеживаются).