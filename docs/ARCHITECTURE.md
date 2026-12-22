# Архитектура «Рой» (hive)

Актуальное состояние проекта. Источник истины по требованиям — [Спецификация v2.6](spec-v2.1.md) (v2.3 + патч v2.4 «конвейер плагинов» + патч v2.6 «решения этапа 1 + BYO GitHub»).
Правила работы — [AGENTS.md](../AGENTS.md).

Статус: **этап 1 — логика ядра** (см. дорожную карту в разделе 5).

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

Пакет `roy-core`, edition 2021. Зависимости: serde, serde_json, uniffi (proc-macros + CLI), qrcode (QR-генерация), rusqlite (SQLite-хранилище, фича `bundled`); dev-зависимости: proptest.

### 2.1 Интеграция с Kotlin через uniffi

Ядро экспортируется в Android через **uniffi 0.33** (proc-macros, не UDL):

- **Rust-типы** аннотированы `#[derive(uniffi::Record/Enum/Object)]` и `#[uniffi::export]`.
- **Kotlin-биндинги** генерируются из скомпилированной `.so` во время сборки Gradle:
  - Задача `generateUniFFIBindings` в `android/app/build.gradle.kts` запускает `cargo run --bin uniffi-bindgen -- generate <lib.so> --language kotlin`.
  - Сгенерированный код кладётся в `build/generated/uniffi-bindings/` и добавляется в source set.
  - Конфигурация в `core/uniffi.toml`: `package_name = "com.hive.messenger.core"`, `cdylib_name = "roy_core"`, `java_8_compatible = true` (minSdk 26).
- **Кросс-компиляция** через плагин `rust-android-gradle 0.10.0`:
  - Блок `cargo { ... }` в `app/build.gradle.kts` настраивает модуль, libname, targets (arm64/arm/x86/x86_64), apiLevel 26, profile release.
  - Плагин создаёт задачи `cargoBuild{Target}`, которые компилируют Rust и копируют `.so` в `build/rustJniLibs/android/{abi}/`.
  - AGP автоматически упаковывает `.so` в APK.
- **Зависимости Kotlin-клиента**: JNA 5.19.1 (FFI мост), kotlinx-coroutines-core 1.6.4 (async support).

### 2.2 Реализовано (этап 1 — логика ядра)

Реализовано (этап 1 — логика ядра):

- `src/types.rs` — контракты данных спецификации:
  - `MessageType` — все типы сообщений из spec §4.1 (контентные, служебные, игровые) с методом `default_priority()`;
  - `Priority` — High/Bulk (spec §4.2): bulk не занимает эфир, пока есть непереданные high;
  - `limits` — константы: очередь 500 сообщений / 2 МиБ / 50 на получателя / TTL 7 дней (spec §5.1), TTL релея 72 ч (spec §5.3), группа ≤50 (spec §3), видео ≤1 мин / ≤50 МБ (spec §4.3);
  - `ForwardedFrom` — метаданные межгрупповой пересылки (spec §4.4);
  - псевдонимы `PeerId`, `GroupId`, `MessageId` (единый peer_id для mesh и релея, spec §2.3).
- `src/message.rs` — `Message` (id, sender, recipient, тип, приоритет, payload, size, метаданные пересылки) и `Dedup` — реестр дедупликации по `MessageId` (spec §2.3, §5.2). Экспортирован в Kotlin как uniffi-объект (`Mutex`-паттерн).
- `src/queue.rs` — `Outbox`: очередь store-and-forward с ограничениями spec §5.1 (500 сообщений / 2 МиБ / 50 на получателя), `drop_oldest` с явными событиями `DropEvent` (молчаливое удаление запрещено), `QueueLimits` (уменьшается пользователем), `next`/`pop_next` — high первым, затем bulk (spec §4.2).
- `src/persistent_queue.rs` — `PersistentOutbox`: персистентная очередь store-and-forward в SQLite (таблица `outbox`), переживает рестарт приложения (spec §5.1.1). `push` возвращает события `drop_oldest`, `pop_next` — high первым затем bulk, `drop_expired` — TTL 7 дней с событиями `DropReason::Expired`. Используется в боевом пути чата (вместо内存ного `Outbox`).
- `src/routing.rs` — `route()`: выбор транспорта по приоритету и типу (spec §4.2, §4.3): high → BLE; фото/файлы → Wi-Fi Direct, иначе BLE; короткое видео → Wi-Fi Direct → gateway → `VideoBlocked` (диалог отмены). Экспортирован в Kotlin: `TransportAvailability` (Record), `Route` (Enum с данными → sealed class), `VideoBlockedReason` (Enum), функция `route()`.
- `src/groups.rs` — группы и вход по паролю (spec §3): `Group` (участники, эпоха ключа, лимит 50), `join()` с `JoinResult` (plain-enum: Ok/WrongPassword/GroupFull — uniffi экспортирует в Kotlin как enum class), `rotate()`/`change_password()` → `KeyRotation`, `GroupInvite` (содержимое QR), `create_invite()` (генерация приглашения), `generate_invite_qr()` (QR-матрица через qrcode crate). Экспортированы в Kotlin: `Group` как uniffi-объект (`Mutex`-паттерн, `usize`→`u64`, итератор→`Vec`), `JoinResult`/`QrError` как enum (`JoinResult` — plain enum, `QrError` — uniffi::Error), `GroupInvite`/`KeyRotation`/`QrMatrix` как Record, функции `create_invite`/`generate_invite_qr`.
- `src/wire.rs` — компактный бинарный wire-формат для `Message` (spec §2.3, §5.3): `encode_message`/`decode_message`, little-endian, строгая проверка (Truncated, InvalidUtf8, UnknownMessageType/Priority, InconsistentSize, TrailingBytes). Экспортированы в Kotlin как uniffi-функции.
- `src/storage.rs` — локальное хранилище сообщений (spec §2.2): `Storage` (uniffi-объект, `Mutex<Connection>`), таблица `messages` с индексом `(chat_id, created_at)`, `Direction` (In/Out), `StoredMessage` (Record), `ChatSummary` (Record: chat_id, message_count, last_message_at), `StorageError` (uniffi::Error). Методы: `open(path)`, `insert(message, direction, chat_id, created_at)`, `list(chat_id, limit)`, `count()`, `list_chats()`. Payload — BLOB, метаданные пересылки — JSON. Экспортированы в Kotlin: `Storage` как объект, `Direction`/`StoredMessage`/`ChatSummary`/`StorageError`.
- Тесты: юнит-тесты соответствия констант и приоритетов; property-based тесты (proptest) — очередь соблюдает все три ограничения и явно регистрирует каждое удаление; передача забирает high первым, затем bulk (идея контрактного подхода Rattle, spec §2.2).

Планируется (этапы 2–4): controlled-flooding с TTL, криптография (AES-GCM / ChaCha20-Poly1305), BLE/Wi-Fi Direct транспорты, gateway, публичный релей.

## 3. Android-клиент `android/`

- Стек: Kotlin 2.0.21, Jetpack Compose (BOM 2024.11), AGP 8.7.2, Gradle 8.9 (устанавливается CI-экшеном, wrapper в репозитории не нужен), JVM target 17.
- `minSdk 26`, `targetSdk 35`, `compileSdk 35` (spec §10).
- `applicationId = com.hive.messenger`, пакет `com.hive.messenger`.
- `AndroidManifest.xml`: права BLE (Android 12+ `BLUETOOTH_SCAN`/`BLUETOOTH_CONNECT` и legacy до API 30), Wi-Fi Direct/Aware (`NEARBY_WIFI_DEVICES` с `neverForLocation`), INTERNET. Транспорты объявлены `<uses-feature required="false">` — fallback на BLE (spec §10).
- `MainActivity` + `RoyApp` — корневой экран этапа 1: список чатов (`ChatsScreen`) и экран чата (`ChatScreen`) с навигацией список↔чат; запуск `BleTransport` с runtime-разрешениями BLE (Android 12+ `BLUETOOTH_SCAN`/`CONNECT`, legacy `ACCESS_FINE_LOCATION`); входящие сообщения маршрутизируются в активный чат; плюс smoke-тест связки Kotlin ↔ Rust (`Outbox`, `route()`, `Group`, `Dedup`, `encodeMessage`/`decodeMessage`, `createInvite`/`generateInviteQr`) через uniffi/JNA.
- `transport/` — BLE-транспорт (spec §2.1): `RoyBleProfile` (UUID сервиса/характеристик), `BleFraming` (кадрирование под MTU: 1 байт заголовок + до 127 байт данных, бит продолжения), `BleTransport` (simultaneous: GATT-сервер с RX/TX характеристиками + клиент сканирование/подключение, advertising через `BluetoothLeAdvertiser`). Связан с чатом: `ChatState.send()` → `encodeMessage` → `transport.send`; входящий байт-массив → `decodeMessage` → `Storage.insert` → лента (A.2b).
- `ui/chats/` — список чатов: `ChatsScreen` (карточки чатов из `Storage.list_chats`, кнопка «Создать группу»), `ChatsState`.
- `ui/chat/` — экран чата: `ChatScreen` (лента `LazyColumn` с пузырями, поле ввода с `imePadding` и haptic, баннер drop_oldest), `ChatState` (send → `PersistentOutbox.push` с явными событиями drop + `drain()` → `popNext` → `encodeMessage` → `transport.send`; onIncoming → `decodeMessage` → `Dedup.insert` → `Storage.insert` + лента; spec §5.1.1/§5.2.1).
- `ui/create/` — создание группы: `CreateGroupScreen` (название + пароль → `Group` + `createInvite` + `generateInviteQr`), `QrCodeView` (QR-матрица на Canvas, row-major булев массив), `CreateGroupState`.
- `ui/join/` — вход по QR (spec §3): `JoinGroupScreen` (CameraX PreviewView + ImageAnalysis → ZXing-декодер → `parseInviteQr` → ввод пароля → `Group.join`), `InviteQr` (парсинг JSON-содержимого QR), `JoinGroupState`. TODO: синхронизация состояния группы между устройствами (этап 2).
- **Подпись**: debug — стандартный debug-ключ Android SDK; release — стабильный PKCS12-keystore из CI-секретов (`KEYSTORE_BASE64` и др.), чтобы APK переустанавливался на телефоне без ошибок подписи. Ключ генерируется скриптом `.signing/gen_key.py` (PKCS12, RSA-2048, CN=roy) и хранится вне репозитория (`.signing/` в `.gitignore`); в репозиторий кладётся только шаблон `github-secrets.txt` для ручного добавления секретов.
- **i18n**: строки в `res/values/strings.xml` (английский, по умолчанию) и `res/values-ru/strings.xml` (русский). Захардкоженные строки в коде запрещены — все тексты только через ресурсы. Правила — AGENTS.md §2.

## 4. CI (GitHub Actions)

Весь запуск только в CI; локально — только git (AGENTS.md).

Workflow `CI` (`.github/workflows/ci.yml`), срабатывает на push в `main`, pull request и вручную:

| Джоб | Что делает |
|---|---|
| Rust core | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| Android debug APK | Rust toolchain с Android targets → `gradle assembleDebug` → проверка наличия `libroy_core.so` для всех 4 ABI в APK; артефакт `roy-debug-apk` |
| Android release APK (signed) | Аналогично debug + подпись из CI-секретов; артефакт `roy-release-apk` (только не-PR) |

Android SDK присутствует в образах ubuntu-latest runner'ов; Gradle устанавливается экшеном `gradle/actions/setup-gradle`. Кэш Rust — `Swatinem/rust-cache`.

Секреты подписи (`KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, `KEY_PASSWORD`) задаются в GitHub → Settings → Secrets and variables → Actions; значения берутся из `.signing/github-secrets.txt`. Без секретов job release-сборки падает с явной ошибкой (fail-fast).

## 5. Дорожная карта (spec §11)

- [x] Этап 0 — скелет: спецификация, структура репозитория, CI, контракты ядра, i18n-фундамент
- [~] Этап 1 (MVP): логика ядра (очередь, дедупликация, маршрутизация, группы) и экспорт в Kotlin — готово; BLE-транспорт, QR + пароль, UI — впереди
- [ ] Этап 2 — медиа: фото/файлы через Wi-Fi Direct; bulk-очередь; приоритеты
- [ ] Этап 3 — гибрид: динамический gateway; публичный релей (TTL 72 ч); связь с удалёнными; отмена видео без Wi-Fi Direct/gateway
- [ ] Этап 4 — видео ≤1 мин / ≤50 МБ через Wi-Fi Direct или релей
- [ ] Этап 5 — LLM-бот: ключ пользователя, область видимости, ответ только на прямое обращение
- [ ] Этап 6 — игровой headless-API: send/onMessage/getHistory/sendDM/onPeerState
- [ ] Этап 7 — плагины игр: APK, DexClassLoader, подпись, UI в контейнере хоста, передача APK через mesh
- [ ] Этап 8 — игровой LLM-бот: game_state/game_move, MCP-инструменты, fallback, кэширование
- [ ] Этап 9 — iOS: переиспользование Rust-ядра, Swift-клиент
- [ ] Этап 10 — DPI-устойчивость: WSS-транспорт, браузерный TLS-отпечаток, jitter/padding, динамический список релеев, детекция троттлинга и fallback (spec §14)
- [ ] Этап 11 — орфография: Hunspell-ru, отключаемая, по умолчанию выкл. (spec §15.2)
- [ ] Этап 12 — гео-каналы: адресация по geohash, local_only, TTL 24 ч, по умолчанию выкл. (spec §15.3)
- [ ] Этап 13 — транскрибация: опциональный плагин, on-device модель (spec §15.4)
- [ ] Этап 14 — AI-диспетчер шума: сворачиваемые дайджесты, on-device, по умолчанию выкл. (spec §15.5)

## 6. Открытые вопросы

- ~~Связка ядро ↔ клиент: uniffi (UDL) + cargo-ndk, генерация Kotlin-биндингов в CI — подход по spec §2.2; требует настройки Gradle/CI.~~ **Решено**: uniffi proc-macros + rust-android-gradle, генерация биндингов при сборке (см. §2.1).
- Реализация BLE-транспорта и store-and-forward поверх ядра (этап 1 MVP).
- Версии экшенов и инструментов фиксируются в CI и обновляются осознанно (deprecation-предупреждения отслеживаются).
