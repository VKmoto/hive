# Рой (roy)

Офлайн-ориентированный mesh-мессенджер для групп до 50 участников.

- **Платформа:** Android first (minSdk 26); iOS — позднее, без ухудшения Android-версии.
- **Ядро:** Rust (кросс-компиляция через rust-android-gradle, C-ABI через uniffi 0.33 proc-macros).
- **Клиент:** Kotlin + Jetpack Compose.
- **Режим:** гибридный mesh (BLE + Wi-Fi Direct, опционально Wi-Fi Aware) + опциональный интернет-релей; постоянный сервер не требуется.
- **Спецификация:** [docs/spec-v2.9.md](docs/spec-v2.9.md) — v2.9 (v2.8 + патч v2.9 «GRM, модерация, идентичность устройства»), финальная версия к передаче в разработку.
- **Репозиторий:** [github.com/VKmoto/hive](https://github.com/VKmoto/hive).

## Структура репозитория

| Путь | Назначение |
|---|---|
| `docs/spec-v2.9.md` | Спецификация v2.9 (итоговая) |
| `core/` | Rust-ядро: маршрутизация, store-and-forward, очереди, криптография, игровой API; uniffi-экспорт для Kotlin |
| `relay/` | Отдельный Rust-сервис аутентифицированного WSS-релея (TLS завершает reverse proxy) |
| `deploy/relay/` | Dockerfile и Compose для изолированного контейнера релея |
| `android/` | Kotlin-клиент Android (UI, транспорты, разрешения, игровой фронтенд, менеджер плагинов) |
| `.github/workflows/ci.yml` | CI: проверка ядра (fmt/clippy/тесты) и сборка APK |
| `AGENTS.md` | Правила работы: язык, i18n, чистый код, развилки |
| `docs/ARCHITECTURE.md` | Текущая архитектура и дорожная карта |

## Сборка

Все тяжёлые сборки выполняются в GitHub Actions: ноутбук слабый, локально только git и правки файлов.

Push в `main` или pull request запускает workflow **CI**:

- `core` — `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` для Rust-ядра;
- `relay` — fmt/clippy/тесты отдельного Rust-сервиса релея;
- `relay-image` — сборка Docker-образа `roy-relay`, smoke-проверка и artifact `roy-relay-image`;
- `android` — Rust toolchain с Android targets → `gradle assembleDebug` → `testDebugUnitTest` → проверка `libroy_core.so` в APK; artifact `roy-debug-apk`;
- `android-release` — подписанный release-APK (только не-PR); artifact `roy-release-apk`;
- `supply-chain` и `supply-chain-relay` — cargo audit/deny для core и relay.

Локально не требуется ни Rust, ни Gradle, ни Android SDK.

## Статус

Актуальный технический статус и незакрытые работы — в
[ARCHITECTURE.md](docs/ARCHITECTURE.md), прежде всего §5.2–5.7.
Код этапов 1–4 и большая часть этапа 5 прошли CI, но **проверка полного
сценария на реальных устройствах отложена пользователем** и не считается
выполненной. На Infinix X6837 подтверждён только запуск UI после исправления
UniFFI direct ByteBuffer; E2E BLE/Wi‑Fi Direct/WSS через интернет ещё не
подтверждён.

Этап 1 (ядро + интеграция) и этап 2 (криптография, DM, голос/медиа, Telegram-UI) — логика ядра и клиент. Этапы разработки — раздел 11 спецификации v2.9 (авторитетный фактический порядок — §11.1):

- [x] Спецификация v2.9 зафиксирована (v2.8 + патч v2.9 «GRM, модерация, идентичность устройства» + согласованные решения v2.9.1)
- [x] Структура репозитория, CI, Git
- [x] Rust-ядро: контракты данных, очередь store-and-forward, дедупликация, маршрутизация
- [x] Интеграция ядра с Kotlin: uniffi proc-macros, rust-android-gradle, генерация биндингов при сборке, smoke-тест в UI
- [x] Экспорт ядра в Kotlin: маршрутизация (`route`), группы (`Group`, `JoinResult`, `GroupInvite`, `KeyRotation`), дедупликация (`Dedup`), очередь (`Outbox`)
- [x] Wire-формат для `Message`: `encode_message`/`decode_message` (compact binary, little-endian, строгая валидация)
- [x] Групповое шифрование: Sender Keys с AES-256-GCM и подписью автора Ed25519+ML-DSA; старые group-key примитивы остались в ядре историческими и клиентом не используются
- [x] DM-криптография: адресация по X25519 public key, ключ пары ECDH+ML-KEM без group_id/epoch/пароля, `DirectMessageStore` и экран диалога
- [ ] Личные сообщения: запуск нового DM-диалога из пользовательского интерфейса ещё не доведён до готовности
- [x] Голосовые заметки (spec §4.1): Opus через opus-pure (`encode_voice_note`/`decode_voice_note`), `build_voice_message` (high)
- [x] Медиа (spec §4.1, §4.3): `build_photo_message`/`build_file_message`/`build_video_message` (bulk), лимиты видео 60 с / 50 МБ
- [x] BLE-транспорт: `RoyBleProfile`, `BleFraming` (кадрирование под MTU), `BleTransport` (advertising + GATT-сервер + клиент)
- [x] QR-генерация для входа в группу: `create_invite` + `generate_invite_qr` (матрица модулей, `QrMatrix`)
- [x] Локальное хранилище сообщений: `Storage` (SQLite/rusqlite bundled, история чатов, `Direction`/`StoredMessage`/`ChatSummary`)
- [x] UI чата в стиле Telegram: пузыри с группировкой и «хвостиком», время + статус ✓/✓✓, аватар-палитра, единый список чатов с DM-партнёрами
- [x] Голосовая запись: `VoiceRecorder` (AudioRecord PCM) → Opus-кодирование ядром → отправка как Voice (high)
- [x] Прикрепление фото/файла: Photo Picker / SAF GetContent → bulk-очередь; видео через проверку `route()` с диалогом отмены (spec §4.3)
- [x] Создание группы: экран `CreateGroupScreen` (название + пароль) и QR-рендер матрицы на Canvas (`QrCodeView`)
- [x] Связка BLE-транспорта с чатом: отправка через `PersistentOutbox` (персистентная store-and-forward в SQLite, spec §5.1.1) + `Dedup` (дедупликация, spec §5.2.1) + `transport.send`; drop_oldest с явным уведомлением в UI
- [x] Вход по QR: `JoinGroupScreen` (CameraX + ZXing-декодер, парсинг JSON-приглашения, ввод пароля)
- [x] DM-диалог: `DmScreen` (лента личных сообщений, `DirectMessageStore`)
- [x] Этап 2 (остаток): delivered_to/read-подтверждения (✓/✓✓); синхронизация эпохи теперь через подписанные DAG Rotate-события
- [x] Этап 17 (код+CI): auto-join по 10-минутному invite proof, auto-leave, удаление голосованием; Sender Keys в ChatState, ML-KEM-звезда, rekey, DAG-ротация и очистка старых sender keys; сценарий на реальных устройствах отложен
- [x] Этап 3 (код+CI): AEAD-доставка, персистентный outbox, идемпотентность, ACK/Read, локальные статусы ✓/✓✓; устройственная проверка отложена
- [x] Этап 4 (код+CI): BLE + Wi‑Fi Direct вертикальный срез, GATT/сокеты, padded framing, DNS‑SD, multi-hop relay контента/ACK/PK/SenderKey/DAG; реальные устройства отложены
- [~] Этап 5: WSS-клиент OkHttp, challenge-response Ed25519+ML-DSA, padded кадры, WSS-backoff и route-aware SQLite-планировщик, heartbeat, список релеев с failover, подписанная отправка диагностики и ручной выбор AUTO/MESH/INTERNET; relay развёрнут на `relay.aikeybot.ru`. На Infinix подтверждены Android WSS auth/subscribe/publish/heartbeat, отправка диагностики и открытие QR‑камеры; доставка между двумя Android‑устройствами, браузерный TLS-отпечаток (PoC wreq готов) и полная DPI‑маскировка ещё не завершены
- [ ] Этапы 6–9: gateway/mailbox/relay scheduler, видео через интернет, LLM-бот, игровой API, плагины игр, iOS
- [ ] Этап 10: полная DPI-устойчивость интернет-канала (spec §14), за пределами уже реализованных padding/jitter/heartbeat/failover
- [ ] Этапы 11–14: орфография, гео-каналы, транскрибация, AI-диспетчер шума (spec §15)
- [ ] Этапы 16, 25–27: DAG + анти-entropy реализованы (CI); GRM, модерация и идентичность устройства для модерации (spec §23–26) — нет

## Ближайшие шаги

1. ~~Подключить Rust-ядро к клиенту: uniffi-биндинги + cargo-ndk (C-ABI), Gradle-плагин для сборки `.so`.~~ **Готово**: uniffi 0.33 proc-macros + rust-android-gradle 0.10.0, биндинги генерируются при сборке, smoke-тест в UI.
2. ~~Экспортировать маршрутизацию, группы и дедупликацию в Kotlin.~~ **Готово**: `route()`, `Group`/`JoinError`/`GroupInvite`/`KeyRotation`, `Dedup` — всё доступно клиенту через uniffi.
3. ~~Реализовать BLE-транспорт и wire-формат для `Message`.~~ **Готово**: `encode_message`/`decode_message` + `RoyBleProfile`/`BleFraming`/`BleTransport` (advertising через `BluetoothLeAdvertiser`, GATT-сервер + клиент).
4. ~~UI чата: список чатов, отправка/получение сообщений (spec §11).~~ **Готово**: Telegram-пузыри, `ChatsScreen` + `ChatScreen` с навигацией список↔чат.
5. ~~Голосовые заметки и медиа (spec §4.1, §4.3).~~ **Готово**: Opus-запись (`VoiceRecorder` + opus-pure), прикрепление фото/файлов (bulk-очередь), диалог отмены видео.
6. Устройственная проверка этапов 3–5; завершение браузерного TLS-отпечатка/DPI и затем mailbox/gateway.

## Пакетные имена

- Android applicationId: `com.hive.messenger` (см. `android/app/build.gradle.kts`).

## Лицензия

Проект распространяется под лицензией **Apache License 2.0** — см. файл [LICENSE](LICENSE).
