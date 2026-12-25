# Архитектура «Рой» (hive)

Актуальное состояние проекта. Источник истины по требованиям — [Спецификация v2.9](spec-v2.9.md) (v2.8 + патч v2.9 «GRM, модерация, идентичность устройства»).
Правила работы — [AGENTS.md](../AGENTS.md).

Статус: этап 2 — криптография, DM, голос/медиа, Telegram-UI и синхронизация
эпохи; этап 16 — ядро DAG и хранение исправлены, анти-entropy в клиенте ещё
не завершена; этап 17 — в работе: примитивы Sender Keys и membership-ядро
есть, но чат ещё не переключён на Sender Keys. Фактическое состояние и
остаток работ — §5.2 (см. дорожную карту в разделе 5).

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

Пакет `roy-core`, edition 2021, лицензия Apache-2.0. Зависимости: serde, serde_json, uniffi (proc-macros + CLI), qrcode (QR-генерация), rusqlite (SQLite-хранилище, фича `bundled`), aes-gcm + pbkdf2 + getrandom (криптография), x25519-dalek + ed25519-dalek (классические ECDH/подписи), **ml-kem 0.3 + ml-dsa 0.1** (постквантовые ML-KEM-768 и ML-DSA-65, этап B), opus-pure (чистый Rust Opus-кодек для голосовых заметок); dev-зависимости: proptest.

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

### 2.2 Реализовано (этапы 1–2 — логика ядра)

- `src/types.rs` — контракты данных спецификации:
  - `MessageType` — все типы сообщений из spec §4.1 (контентные, служебные, игровые) с методом `default_priority()`;
  - `Priority` — High/Bulk (spec §4.2): bulk не занимает эфир, пока есть непереданные high;
- `limits` — константы: очередь 500 сообщений / 256 МиБ (увеличено для фото до 50 МиБ) / 50 на получателя / TTL 7 дней (spec §5.1), TTL релея 72 ч (spec §5.3), группа ≤50 (spec §3), видео ≤1 мин / ≤50 МБ (spec §4.3);
  - `ForwardedFrom` — метаданные межгрупповой пересылки (spec §4.4);
  - псевдонимы `PeerId`, `GroupId`, `MessageId` (единый peer_id для mesh и релея, spec §2.3).
- `src/dedup.rs` — персистентный дедуп (spec §5.2.1): `Dedup` (uniffi-объект, SQLite-таблица `seen_ids`), `insert(id)` → `bool` (INSERT OR IGNORE, `changes>0` = новое), `contains(id)` → `bool`. `DedupError` — uniffi::Error. Заменяет прежний in-memory `HashSet` в `message.rs`: дедуп переживает рестарт приложения.
- `src/message.rs` — `Message` (id, sender, recipient, тип, приоритет, payload, size, метаданные пересылки) и функции-строители: `build_direct_message`, `build_delivery_ack_message` (payload `[kind:u8][acked_id:UTF-8]`, kind=0=delivered/1=read)/`delivery_ack_acked_id`/`delivery_ack_is_read`, **`build_reaction_message`/`parse_reaction`** (реакции, spec §15.9: payload JSON `{message_id, emoji}`, `ReactionData` Record), `build_photo_message`/`build_file_message`/`build_video_message`, `build_voice_message`. Дедуп вынесен в `dedup.rs` (персистентный).
- `src/delivery.rs` — реестр подтверждений доставки/прочтения (spec §5.5): `DeliveryRegistry` (uniffi-объект, SQLite-таблица `acks` PK (message_id, peer_id, kind)), `AckKind` (Delivered/Read), `RegistryStatus` (Sent/Delivered/Read). Методы: `open(path)`, `record_ack(message_id, peer, kind)` → `bool` (идемпотентно, INSERT OR IGNORE), `acked_peers(message_id, kind)` → `Vec<String>` (sorted), `status(message_id)` → `RegistryStatus` (Read > Delivered > Sent). Используется для индикаторов ✓/✓✓ и меню «Посмотрели». `DeliveryRegistryError` — uniffi::Error.
- `src/queue.rs` — `Outbox`: очередь store-and-forward с ограничениями spec §5.1 (500 сообщений / 256 МиБ / 50 на получателя), `drop_oldest` с явными событиями `DropEvent` (молчаливое удаление запрещено), `QueueLimits` (уменьшается пользователем; `default_queue_limits()` — дефолты спецификации), `next`/`pop_next` — high первым, затем bulk (spec §4.2).
- `src/persistent_queue.rs` — `PersistentOutbox`: персистентная очередь store-and-forward в SQLite (таблица `outbox`), переживает рестарт приложения (spec §5.1.1). `push` возвращает события `drop_oldest`, `pop_next` — high первым затем bulk, `drop_expired` — TTL 7 дней с событиями `DropReason::Expired`. **Лимиты настраиваются**: `set_limits`/`limits` (поле `limits: Mutex<QueueLimits>`, `enforce()` применяет текущие лимиты). Используется в боевом пути чата (вместо `Outbox` в памяти).
- `src/routing.rs` — `route()`: выбор транспорта по приоритету и типу (spec §4.2, §4.3): high → BLE; фото/файлы → Wi-Fi Direct, иначе BLE; короткое видео → Wi-Fi Direct → gateway → `VideoBlocked` (диалог отмены). Экспортирован в Kotlin: `TransportAvailability` (Record), `Route` (Enum с данными → sealed class), `VideoBlockedReason` (Enum), функция `route()`.
- `src/groups.rs` — группы и вход (spec §3): `Group` (участники, эпоха, лимит 50), `join()` с `JoinResult`, `rotate()`/`change_password()`, `GroupInvite` (group_id, epoch, expires_at, HMAC-SHA256 invite_token), `create_invite(group,epoch,password,now)` с TTL 600 секунд, `verify_invite` (constant-time HMAC + TTL), `generate_invite_qr`. Для genesis proof проверяется без TTL (исходное приглашение может истечь, пока группа живёт); обычный join проверяет TTL. Экспортированы также исторические `build_group_key_rotate_payload`/`parse_group_key_rotate_payload` (payload эпохи для DAG Rotate). Состав — membership-лог §23.10.
- `src/wire.rs` — компактный бинарный wire-формат для `Message` (spec §2.3, §5.3): `encode_message`/`decode_message`, little-endian, строгая проверка (Truncated, InvalidUtf8, UnknownMessageType/Priority, InconsistentSize, TrailingBytes). Экспортированы в Kotlin как uniffi-функции.
- `src/storage.rs` — локальное хранилище сообщений (spec §2.2): `Storage` (uniffi-объект, `Mutex<Connection>`), таблица `messages` с индексом `(chat_id, created_at)`, `Direction` (In/Out), `StoredMessage` (Record), `ChatSummary` (Record: chat_id, message_count, last_message_at), `StorageError` (uniffi::Error). Методы: `open(path)`, `insert(message, direction, chat_id, created_at)`, `list(chat_id, limit)`, `count()`, `list_chats()`. Payload — BLOB, метаданные пересылки — JSON. Экспортированы в Kotlin: `Storage` как объект, `Direction`/`StoredMessage`/`ChatSummary`/`StorageError`.
- `src/crypto.rs` — криптография mesh-пакетов (spec §7): AES-256-GCM с AAD = байты `message_id` (шифрпривязан к id, подмена id без ключа делает пакет нечитаемым), формат `[nonce (12) || ciphertext || tag (16)]`. `derive_group_key`/`derive_dm_key` — вывод ключа через PBKDF2-HMAC-SHA256 (100 000 итераций, префикс соли версионирует схему). **Этап B (PQ)**: `generate_group_epoch_secret` (32 случайных байта), `derive_group_key_pq` (PBKDF2 из password‖pq_secret, соль `roy-group-key-pq-v1`), `wrap_group_secret_for_member`/`unwrap_group_secret_for_member` (AES-GCM под ML-KEM общим секретом участника, звезда). `encrypt_message`/`decrypt_message` и `encrypt_message_payload`/`decrypt_message_payload`. `CryptoError` — plain-enum (uniffi экспортирует варианты в Kotlin как `enum class`; урок: `#[derive(uniffi::Error)]` enum в Kotlin не экспортирует варианты).
- `src/post_quantum.rs` — **этап B (PQ)**: ML-KEM-768 (инкапсуляция ключа, FIPS 203) и ML-DSA-65 (подписи, FIPS 204). `generate_ml_kem_keypair`/`generate_ml_dsa_keypair` (Record'ы `MlKemKeyPair`/`MlDsaKeyPair`), `ml_kem_encapsulate`/`ml_kem_decapsulate` (общий секрет 32 байта, ciphertext 1088 байт), `ml_dsa_sign`/`ml_dsa_verify` (подпись 3309 байт). Приватные ключи (seed'ы) никогда не передаются по сети — только публичные.
- `src/identity.rs` — **этапы 17 + B (MLS + PQ)**: X25519 ECDH + Ed25519 подпись + ML-KEM + ML-DSA для DM. `IdentityKeyPair` (Record, 8 полей: X25519 secret/public, Ed25519 secret/public, ML-KEM seed/public, ML-DSA seed/public), `generate_identity_keypair()` (4 пары ключей), `public_keys_from_identity` (PublicKeys Record), `derive_shared_secret` (ECDH), `derive_dm_key_ecdh` (классический DM-ключ), **`derive_dm_key_hybrid`** (гибридный X25519+ML-KEM DM-ключ, этап B). `build_public_key_exchange_payload_v2`/`parse_public_key_exchange` — **exchange v2** (6573 байт: x25519_pk 32 + mlkem_ek 1184 + ed25519_pk 32 + mldsa_vk 1952 + sig_ed25519 64 + sig_mldsa 3309), двойная подпись (Ed25519 + ML-DSA) по первым 3200 байтам; `parse_public_key_exchange` поддерживает v1 (128 байт, только X25519) и v2. Тесты: roundtrip, симметрия, подписи valid/tampered, PQ roundtrip.
- `src/identity_store.rs` — **этапы 17 + B (MLS + PQ)**: хранение keypair. `IdentityStore` (uniffi Object, SQLite `roy_identity.db`), таблица `identity_keys` (id=1, **8 колонок**: + PQ-колонки `secret_kem_blob`, `public_kem_key`, `secret_signing_pq_blob`, `public_signing_key_pq`) — один keypair на устройство; таблица `peer_keys` (**5 колонок**: peer_id, public_key X25519, mlkem_public, ed25519_public, mldsa_public) — полные публичные наборы участников; таблица **`dm_shared_secrets`** (KEM-секреты пар, упорядоченная пара participant_a/participant_b). Приватные ключи шифруются **Android Keystore** (non-extractable) на стороне клиента: Rust-ядро хранит только ciphertext-блобы. API: `open(path)`, `save_identities(IdentityBlobs)`, `load_identities() -> Option<IdentityBlobs>`, `has_identities()`, `save_peer_key`/`get_peer_key` (старый формат v1), **`save_peer_public_keys`/`get_peer_public_keys`** (полный набор v2), `list_peers`, **`save_dm_shared_secret`/`get_dm_shared_secret`/`delete_dm_shared_secret`** (KEM-секрет пары). `IdentityBlobs` (Record, **8 полей**: + `secret_kem_blob`, `public_kem_key`, `secret_signing_pq_blob`, `public_signing_key_pq`). `PeerPublicKeys` (Record: peer_id + 4 публичных ключа). Миграция: старые БД мигрируются через `ALTER TABLE ADD COLUMN` (检查 `pragma_table_info`). `IdentityStoreError` — только `Database`.
- `src/vault.rs` — хранилище учётных данных групп (spec §7): `GroupVault` (uniffi-объект, SQLite-таблица `group_credentials`), `GroupCredentials` (Record: group_id, password, epoch). `save`/`get`/`set_epoch`/`set_password`/`remove`. Ключ группы выводится из `(group_id, epoch, password)` ([`derive_group_key`](#srccryptors)); эпоха обновляется при ротации (`set_epoch`) и синхронизируется между устройствами через `group_key_rotate`.
- `src/direct_message.rs` — личные сообщения (DM, spec §7): отдельная сущность `DirectMessage` (id, sender, recipient, payload, createdAt) с шифрованием ключом пары; `DirectMessageStore` (uniffi-объект, SQLite) — `open(path, device_public_key)` / `insert(id, sender, recipient, payload, created_at, delivery_status, device_secret)` / `list(peer_id, limit, device_secret)` / `list_peers` (сводка партнёров `PeerSummary`). **At-rest шифрование DM** (этап 17, MLS): payload шифруется **устройство-специфичным** ключом (`derive_dm_at_rest_key(device_secret, device_public_key)` = PBKDF2 из приватного ключа устройства + соль из публичного). Ключ **персональный**, не парный: каждый участник шифрует свои DM только своим ключом; другой участник, получивший БД, не может её расшифровать (у него нет device_secret). Приватный ключ устройства расшифровывается в RAM из Android Keystore при старте. DM не читаются ботом; доступ к чужим DM технически невозможен. **DM остаются после выхода из группы** (модель Telegram, решение v2.8 — spec §3): история DM привязана к паре ключей и не удаляется при выходе участника.
- `src/voice.rs` — голосовые заметки (spec §4.1): `encode_voice_note`/`decode_voice_note` через **opus-pure 0.2** (чистый Rust, настоящий Opus). Кадры по 20 мс, `Application::Voip`, 32 кбит/с моно / 64 кбит/с стерео; payload `[magic "ROYV" || duration u32 || rate u32 || channels u16 || packet_count u16 || (len u16 || packet)*]`. `build_voice_message` — `MessageType::Voice` с приоритетом high. Лимит 5 минут. `VoiceError`/`VoiceAudio` — plain-enum/Record для uniffi.
- `src/media.rs` — медиа-сообщения (spec §4.1, §4.3): `build_photo_message`/`build_file_message`/`build_video_message` — `MessageType::Photo`/`File`/`ShortVideo` с приоритетом **bulk**. Видео проверяется по лимитам §4.3 (`limits::MAX_VIDEO_DURATION` 60 с, `MAX_VIDEO_BYTES` 50 МиБ). `MediaError` — plain-enum.
- Тесты: юнит-тесты соответствия констант и приоритетов; property-based тесты (proptest) — очередь соблюдает все три ограничения и явно регистрирует каждое удаление; передача забирает high первым, затем bulk (идея контрактного подхода Rattle, spec §2.2); тесты crypto roundtrip, DM, voice encode/decode, media-лимитов.

Планируется (этапы 3–4): controlled-flooding с TTL, Wi-Fi Direct транспорт, gateway, публичный релей.

## 3. Android-клиент `android/`

- Стек: Kotlin 2.0.21, Jetpack Compose (BOM 2024.11), AGP 8.7.2, Gradle 8.9 (устанавливается CI-экшеном, wrapper в репозитории не нужен), JVM target 17.
- `minSdk 26`, `targetSdk 35`, `compileSdk 35` (spec §10).
- `applicationId = com.hive.messenger`, пакет `com.hive.messenger`.
- `AndroidManifest.xml`: права BLE (Android 12+ `BLUETOOTH_SCAN`/`BLUETOOTH_CONNECT` и legacy до API 30), Wi-Fi Direct/Aware (`NEARBY_WIFI_DEVICES` с `neverForLocation`), INTERNET, камера (QR-вход), микрофон (`RECORD_AUDIO`, голосовые заметки). Транспорты объявлены `<uses-feature required="false">` — fallback на BLE (spec §10).
- `MainActivity` + `RoyApp` — корневой экран: список чатов (`ChatsScreen`) и экран чата (`ChatScreen`) с навигацией список↔чат; DM-диалог (`DmScreen`); запуск `BleTransport` с runtime-разрешениями BLE (Android 12+ `BLUETOOTH_SCAN`/`CONNECT`, legacy `ACCESS_FINE_LOCATION`), плюс runtime-разрешения камеры (QR-вход) и микрофона (голосовые заметки); входящие сообщения маршрутизируются в активный чат; плюс smoke-тест связки Kotlin ↔ Rust (`Outbox`, `route()`, `Group`, `Dedup`, `encodeMessage`/`decodeMessage`, `createInvite`/`generateInviteQr`) через uniffi/JNA. **Identity keypair** (`loadOrCreateIdentityKeyPair`): загрузка/генерация keypair (8 полей: X25519 + Ed25519 + ML-KEM + ML-DSA), шифрование приватных ключей Android Keystore (AES-256-GCM, non-extractable), **PQ-миграция** (если PQ-поля пусты — генерация ML-KEM/ML-DSA пар с сохранением классических ключей). Keystore-лямбды (`keystoreEncrypt`/`keystoreDecrypt`) передаются в `ChatState` для шифрования KEM-секретов пар.
- `transport/` — BLE-транспорт (spec §2.1): `RoyBleProfile` (UUID сервиса/характеристик), `BleFraming` (кадрирование под MTU: 1 байт заголовок + до 127 байт данных, бит продолжения), `BleTransport` (simultaneous: GATT-сервер с RX/TX характеристиками + клиент сканирование/подключение, advertising через `BluetoothLeAdvertiser`). Связан с чатом: `ChatState.send()` → `encodeMessage` → `transport.send`; входящий байт-массив → `decodeMessage` → `Storage.insert` → лента (A.2b).
- `ui/chats/` — список чатов: `ChatsScreen` (карточки чатов из `Storage.list_chats`, кнопка «Создать группу»), `ChatsState`.
- `ui/chat/` — экран чата: `ChatScreen` (лента `LazyColumn` с Telegram-пузырями: группировка по отправителю, «хвостик» у последнего в серии, время + статус ✓/✓✓, аватар-палитра), поле ввода с кнопками прикрепления фото/файла, записью голоса и отправкой; баннер drop_oldest; диалог отмены видео (`VideoBlocked`, spec §4.3). `ChatState` (send → `PersistentOutbox.push` с явными событиями drop + `drain()` → `popNext` → `encodeMessage` → `transport.send`; onIncoming → `decodeMessage` → `Dedup.insert` (fail-open) → `Storage.insert` + лента; spec §5.1.1/§5.2.1). Голосовая запись: `audio/VoiceRecorder` (AudioRecord PCM 16-бит → f32) → `encodeVoiceNote` → `MessageType::Voice` (high). Медиа: `PickVisualMedia` (фото) / `GetContent` (файл) → `buildPhotoMessage`/`buildFileMessage`/`buildVideoMessage` (bulk) → очередь; видео проходит проверку `route()` и при `VideoBlocked` показывает диалог отмены. **Синхронизация состояния группы (этап 2, spec §7)**: сбрасываемый кэш ключа (`groupKeyCache`/`invalidateGroupKey`); приём `GROUP_KEY_ROTATE` (`applyGroupKeyRotate`: `setEpoch` в `GroupVault`, монотонность — только более новая эпоха); отправка `sendKeyRotate` (эпоха+1, `build_group_key_rotate_payload`, очередь). **Этап B (PQ)**: гибридный DM-ключ (`establishDmPair`: X25519 ECDH + ML-KEM инкапсуляция, кэш KEM-секретов пар в `IdentityStore`), flag-фрейминг DM (`[flag:u8][ML-KEM ct (1088 Б), если flag=1][AES-GCM пакет]`), exchange v2 (`buildPublicKeyExchangePayloadV2`), PQ-ротация группы (`sendKeyRotate`: генерация секрета эпохи, `setPqSecret`, доставка участникам зашифрованным под их ML-KEM ключ — звезда). Кнопка ротации в шапке чата (`MainActivity`). **delivered_to (spec §5.5)**: `DeliveryRegistry` в `ChatState` — при приёмке `DELIVERY_ACK` запись delivered/read-ACK в реестр; индикаторы ✓/✓✓ из реестра (`getDeliveryStatus`); долгое нажатие на исходящее сообщение → меню «Посмотрели» (`ReadPeersDialog`: список прочитавших peer_id, «Пока никто не просмотрел»); `markRead` — отправка read-ACK при просмотре. **Реакции (spec §15.9)**: состояние `reactions` (message_id → peer_id → emoji); входящие `REACTION` → `applyReaction`; долгое нажатие → `ReactionPickerDialog` (быстрые реакции, «Убрать реакцию», «Посмотрели» для исходящих); чипы `ReactionChips` под пузырём (эмодзи + счётчик участников); `sendReaction`/`removeReaction` — отправка через очередь.
- `ui/create/` — создание группы: `CreateGroupScreen` (название + пароль → `Group` + `createInvite` + `generateInviteQr`), `QrCodeView` (QR-матрица на Canvas, row-major булев массив), `CreateGroupState`.
- `ui/join/` — вход по QR (spec §3): `JoinGroupScreen` проверяет `expiresAt`, `verifyInvite(GroupInvite,password,now)` и создаёт подписанный Join с HMAC proof (`membershipJoinPayloadFor`); после входа `sendDagManifest`/`proposeOwnJoinIfNeeded` транслируют событие и DAG. `InviteQr` парсит expires_at из JSON. Состав — auto-join по proof, leave автора, remove по голосам (§23.10).
- `ui/dm/` — экран личных сообщений (DM, spec §7): `DmScreen`/`DmState` (`DirectMessageStore.insert`/`list`), пузыри DM в Telegram-стиле, поле ввода; DM-партнёры показываются в едином списке чатов (`ChatsScreen`).
- `ui/settings/` — экран настроек (этап 2, spec §5.1): `SettingsScreen`/`SettingsState` — настройка лимитов очереди (`PersistentOutbox.setLimits`), валидация «не выше максимума спецификации», уведомления о drop_oldest при уменьшении. Открывается из шапки списка чатов.
- `audio/` — `VoiceRecorder`: захват PCM 16-бит LE моно с микрофона через `AudioRecord` (поток чтения в daemon-потоке, буферизация), `toFloatArray` (16-бит → f32 [-1,1]) для ядра; требует разрешение `RECORD_AUDIO`.
- **Подпись**: debug — стандартный debug-ключ Android SDK; release — стабильный PKCS12-keystore из CI-секретов (`KEYSTORE_BASE64` и др.), чтобы APK переустанавливался на телефоне без ошибок подписи. Ключ генерируется скриптом `.signing/gen_key.py` (PKCS12, RSA-2048, CN=roy) и хранится вне репозитория (`.signing/` в `.gitignore`); в репозиторий кладётся только шаблон `github-secrets.txt` для ручного добавления секретов.
- **i18n**: строки в `res/values/strings.xml` (английский, по умолчанию) и `res/values-ru/strings.xml` (русский). Захардкоженные строки в коде запрещены — все тексты только через ресурсы. Правила — AGENTS.md §2.

## 4. CI (GitHub Actions)

Весь запуск только в CI; локально — только git (AGENTS.md).

Workflow `CI` (`.github/workflows/ci.yml`), срабатывает на push в `main`, pull request и вручную:

| Джоб | Что делает |
|---|---|
| Rust core | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| Supply chain | `cargo generate-lockfile` → `cargo-audit` (RustSec DB) + `cargo-deny` (лицензии, дубликаты, источники; конфиг `core/deny.toml`) |
| Android debug APK | Rust toolchain с Android targets → `gradle assembleDebug` → проверка наличия `libroy_core.so` для всех 4 ABI в APK; артефакт `roy-debug-apk` |
| Android release APK (signed) | Аналогично debug + подпись из CI-секретов; артефакт `roy-release-apk` (только не-PR) |

Android SDK присутствует в образах ubuntu-latest runner'ов; Gradle устанавливается экшеном `gradle/actions/setup-gradle`. Кэш Rust — `Swatinem/rust-cache`.

Секреты подписи (`KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, `KEY_PASSWORD`) задаются в GitHub → Settings → Secrets and variables → Actions; значения берутся из `.signing/github-secrets.txt`. Без секретов job release-сборки падает с явной ошибкой (fail-fast).

## 5. Дорожная карта (spec §11)

- [x] Этап 0 — скелет: спецификация, структура репозитория, CI, контракты ядра, i18n-фундамент
- [x] Этап 1 (MVP): логика ядра (очередь, дедупликация, маршрутизация, группы) и экспорт в Kotlin; BLE-транспорт, QR + пароль, Telegram-UI, хранилище — готово
- [x] Этап 2 (частично): криптография mesh-пакетов AES-GCM, DM, голосовые заметки (Opus), медиа (фото/файлы), bulk-очередь, диалог отмены видео — готово
- [x] Этап 2 (мелкие хвосты): персистентный дедуп (SQLite), криптостойкий invite_token (getrandom), лимиты очереди в настройках (SettingsScreen), синхронизация состояния группы — репликация эпохи через `group_key_rotate` — готово
- [x] Этап 17 (MLS, частично): X25519 ECDH + Ed25519-подпись для DM (Signal-подход) — `identity.rs` (keypair X25519+Ed25519, ECDH, DM-ключ, подписанный PublicKeyExchange), `identity_store.rs` (хранение keypair + peer_keys, приватные ключи шифруются Android Keystore), интеграция в ChatState (только ECDH, без fallback на PBKDF2) — готово (ядро + клиент)
- [x] **Этап B (постквантовая криптография)**: ML-KEM-768 + ML-DSA-65 — `post_quantum.rs` (генерация пар, инкапсуляция/декапсуляция, подписи), гибрид в `identity.rs` (IdentityKeyPair 8 полей, exchange v2 6573 байта с двойной подписью, derive_dm_key_hybrid), PQ-группа (`crypto.rs`: generate_group_epoch_secret, derive_group_key_pq, wrap/unwrap_group_secret_for_member звезда), миграция identity_store (PQ-колонки + dm_shared_secrets), PQ-миграция в MainActivity (Keystore), гибридный DM в ChatScreen (flag-фрейминг, кэш KEM-секретов), PQ-ротация группы (секрет эпохи под ML-KEM ключ каждого участника) — готово (ядро + клиент)
- [x] **Этап B (остаток): welcome-звезда** (spec §24.11): `MessageType::EpochSecret` (wire 19), `build_epoch_secret_message`/`parse_epoch_secret` (`message.rs`: ML-KEM ciphertext + wrapped-секрет + двойная подпись Ed25519/ML-DSA с проверкой по ключам отправителя, fail-closed), клиент `ChatScreen`: приём `EPOCH_SECRET` (проверка подписи → декапсуляция → unwrap → `setPqSecret` → сброс кэша), триггер звезды в `handlePublicKeyExchange` (отправка секрета участнику, у которого появился ML-KEM ключ). Закрывает окно ослабления нового участника до ближайшей ротации. Временные меры — `docs/SECURITY_DEBT.md` (SD-1/SD-2/SD-3) — готово (ядро + клиент)
- [x] **Этап 2 (остаток): delivered_to** (spec §5.5): реестр подтверждений `delivery.rs` (`DeliveryRegistry`, `AckKind`, `RegistryStatus`), ACK-механизм с kind (delivered=0/read=1) в payload, read-ACK при просмотре, индикаторы ✓/✓✓ из реестра, меню «Посмотрели» (список прочитавших) по долгому нажатию на исходящее — готово (ядро + клиент)
- [x] **Этап 24 — реакции на сообщения** (spec §15.9): `MessageType::Reaction` (wire-код 18), `build_reaction_message`/`parse_reaction` (payload JSON `{message_id, emoji}`), состояние `reactions` в `ChatState`, панель выбора (`ReactionPickerDialog`: быстрые реакции 👍❤️🔥😂😮😢, «Убрать реакцию», «Посмотрели» для исходящих), чипы под пузырём (`ReactionChips`: эмодзи + счётчик участников) — готово (ядро + клиент)
- [ ] Этап 3 — гибрид: динамический gateway; публичный релей (TTL 72 ч); связь с удалёнными; отмена видео без Wi-Fi Direct/gateway
- [ ] Этап 4 — видео ≤1 мин / ≤50 МБ через Wi-Fi Direct или релей (клиентский транспорт видео)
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
- [ ] **Этап 16 — DAG + анти-entropy (частично)**: ядро `core/src/dag.rs` (события, двойные подписи, причинная топосортировка, DagStore SQLite, `missing_events`) исправлено и покрыто тестами. Клиент хранит DAG и рассылает манифесты, но запрос/досылка пропусков по манифесту ещё не образует завершённый протокол анти-entropy. Фундамент для churn-ротации (`SECURITY_DEBT.md` SD-3) и модерации (этап 26) готов не полностью; подробности — §5.1 и §5.2.
- [ ] Этап 25 — Group Rendezvous Manifest: детерминированная генерация профилей из секрета группы и эпохи, ротация, расписание с jitter, fallback (spec §24)
- [ ] Этап 26 — Модерация: граница 8, мьют на час, бан 7/30/180 дней, DAG-события (spec §25)
- [ ] Этап 27 — Идентичность устройства для модерации (spec §26). Частично: `derive_peer_id(x25519_public)` в `identity.rs` — детерминированный стабильный peer_id устройства из device-ключей (spec §26.2: «peer_id участника, выведенному из его device-ключей»; hex(SHA-256(префикс `roy-peer-id-v1` || x25519_public)), не привязан к аппаратным идентификаторам). Используется как `author` в DAG-событиях и `sender` в исходящих сообщениях; `group.join` использует настоящий peer_id. Остаётся: логика бана/мьюта (этап 26) и полная замена placeholder-идентичности во всех DM-потоках.

### 5.1 План этапа 16: DAG + анти-entropy

**Цель.** Построить упорядоченный, конкурентно-безопасный фундамент для
membership-событий группы, на котором держатся churn-ротация (spec §24.6) и
модерация (spec §25). Сейчас этих событий нет: эпоха ротируется только
планово, конкурентные ротации невозможны (гонка случайных секретов →
split-brain, см. `SECURITY_DEBT.md` SD-3).

**Модель данных.**
- **Событие** — неизменяемая запись: `(event_id, group_id, author, kind,
  payload, lamport_clock, signature)`, где `kind ∈ {join, leave, remove,
  rotate, moderation}`; `signature` — Ed25519 + ML-DSA ключом автора (как в
  exchange v2). `event_id` — хеш события (идемпотентность/дедупликация).
- **DAG** — граф с рёбрами «предок → потомок» ( causality): каждое событие
  ссылается на множество известных ему событий-предков. Хранится в SQLite
  (`dag_events`, `dag_edges`).
- **Слияние (merge)** — детерминированная топологическая сортировка по
  (lamport_clock, event_id); при расхождении — конфликт разрешается по
  детерминированному правилу (для rotate: монотонность эпохи; для
  join/leave: первое по (clock, event_id) побеждает).

**Анти-entropy.** Периодический обмен «чем я владею, чем ты владеешь»:
участник отправляет peers список своих `event_id` (или Merkle-корень),
получатель досылает недостающие события. Сходимость гарантируется
идемпотентностью вставки + детерминированным слиянием. Триггер: подключение
нового peer, истечение таймера, получение события с неизвестными предками.

**Связь с ротацией (churn-rotation).** После появления DAG: событие `join`
фиксирует состав; ротация эпохи становится **упорядоченным событием** в DAG
(не гонкой) — два конкурентных `rotate` упорядочиваются по (clock, event_id),
секрет должен выводиться из зафиксированного состояния. Это план снятия
`SECURITY_DEBT.md` SD-3; после исправления ядра DAG он ещё НЕ реализован.

**Порядок работ.**
1. ✅ Ядро: `dag.rs` — типы события, вставка/дедупликация, топосортировка,
   слияние; SQLite-хранение; тесты (конкурентная вставка, идемпотентность).
2. ⏳ Анти-entropy: есть типы `MessageType::DagSync`, манифест и чистая
   функция `missing_events`, но в клиенте нет запроса пропусков и корректно
   завершающегося обмена манифестами; `sendDagSync`/`missing_events` не
   вызываются. Обмен манифестами в текущем виде не завершён.
3. ⏳ Интеграция: `join`/`leave` как события; ротация эпохи → событие DAG —
   этап 17 (membership-лог + Sender Keys).
4. ⏳ Клиент (частично): `DagStore` в ChatState, `sendDagManifest` при
   подключении транспорта, `handleDagSync` принимает и проверяет события.
   Запрос/досылка недостающих событий ещё не реализованы; отображение
   состава группы — этап 17.

**Критерии готовности.** Конкурентные `rotate`/`join` от разных участников
приводят к одному согласованному состоянию у всех; после рестарта DAG
восстанавливается из SQLite; анти-entropy сходится за конечное число раундов.

### 5.2 Фактическое состояние этапа 17 после аудита 2026-12-24

- **Membership (политика v2.9.2):** клиент создаёт self-Join genesis
  (создатель) / подписанный Join с HMAC proof (вступивший). Действующие
  участники автоматически применяют Join после проверки HMAC паролем группы
  и TTL 10 минут; Leave применяется по подписи самого уходящего. Голосование
  осталось только для Remove: кворум большинства действующих участников,
  кроме объекта, явные подписанные Vote, первый голос окончателен. Клиент
  умеет propose/voteMembership для Leave/Remove, показывает только заявки на
  удаление; Join/Leave-заявки не ожидают голосов. Активный участник в панели
  состава может нажать «Пригласить» и получить свежий QR на 10 минут
  (`ChatState.createFreshInvite`); старые QR действуют до своего TTL.
  Анти-entropy: manifest →
  request → push, с фильтрацией по группе. **Проверено компиляцией/CI;
  сценарий на реальных устройствах ещё НЕ проверялся.** Приложение ещё ни
  разу не устанавливалось, поэтому совместимость с прежними локальными БД
  не требуется.
- **Идентичность и DM:** `ChatState.selfPeerId` = `derive_group_peer_id(group, pk)`
  (v2, домен+длина group+group+pk), групповые публичные ключи хранятся в
  `group_peer_keys(group_id,peer_id)`, DM — по hex X25519 public key в
  `dm_peer_keys`; DM-ключ ECDH/ML-KEM pair-only (соль из X25519 public keys),
  старые глобальные/DM-функции удалены. `ForwardedFrom` больше не содержит
  original_sender_id. Старые методы `IdentityStore.peer_keys` удалены;
  одноимённая таблица в старых БД остаётся исторической и не читается.
- **Sender Keys в ChatState (основной путь):** `SenderKeysStore` в
  `roy_sender_keys.db`; ключи шифруются Android Keystore до записи.
  Собственный sender key генерируется при первом Join/использовании,
  распаковывается ML-KEM-звездой (`SenderKeyDistribution`, код 21) только
  действующим участникам. `encryptForSend`/`tryDecrypt` используют
  `encrypt_with_sender_key`/`decrypt_with_sender_key`; group-key/plaintext
  fallback в шифровании чата удалён. Dedup перенесён после успешной
  аутентификации; неудачная доставка без ключа не блокирует повтор.
  Авторство: каждое сообщение подписывается Ed25519+ML-DSA ключами
  устройства вместе с group_id/epoch/message_id/sender/recipient/
  message_type и ciphertext; получатель проверяет подпись до AES-GCM и
  побочных эффектов (SD-4 закрыт на уровне ядра/клиента/CI).
- **Ротация:** эпоха меняется подписанным `DagEventKind::Rotate` с payload
  `{"epoch": N}`, который распространяется anti-entropy DAG. Клиент
  применяет максимальную эпоху монотонно, затем генерирует новый случайный
  sender key этой эпохи и рассылает ML-KEM-звездой. `applyPendingMembers`
  сравнивает appliedEvents до/после применения: если действующий участник
  видит auto-join/leave или remove по кворуму, он создаёт Rotate с parents=новые
  membership-события; остальные видят тот же Rotate и переиспользуют его,
  не создавая лишнюю ротацию. Rotate с membership-parents не применяется,
  пока эти события не применены локально; удалённый/не-участник не может
  получить новый sender key. Новый участник получает первый собственный
  ключ. После успешной ротации старые эпохи sender keys удаляются из
  `SenderKeysStore` (`prune_old_sender_keys`). Явный `sendKeyRotate` также создаёт DAG Rotate. Сетевой
  GROUP_KEY_ROTATE больше не отправляется и не меняет эпоху; клиентские
  EPOCH_SECRET/group-key обработчики удалены. В Rust-ядре старые
  group-key/EPOCH_SECRET API и vault.pq_secret пока оставлены как
  исторические/неиспользуемые; клиент их не вызывает.
- **ForwardedFrom:** `original_sender_id` удалён из типа и wire-формата;
  метаданные содержат только group_id+message_id.
- **Надёжная доставка (этап 3, начато):** `PersistentOutbox.remove_sent`
  удаляет служебную запись после успешного `onSuccess` транспорта; `drain`
  держит ровно один send в полёте и при ошибке оставляет сообщение в SQLite.
  Пользовательские сообщения (текст/голос/медиа/DM) после передачи транспорту
  ждут `DeliveryAck`: при отсутствии ACK повторяются с тем же message_id,
  удаляются только ACK; повторная доставка после расшифровки заново присылает
  ACK (закрывает потерю ACK при уже доставленном сообщении).
  Неудача сохраняет `attempt_count` и `next_attempt_at`, задержка
  экспоненциальная 2→4→8→…→300 секунд; `next_to_send` выбирает только
  наступившие попытки, клиент планирует drain на ближайший срок, в том числе
  после рестарта. Очередь помечает человеческий контент
  (`is_user_content`: text/voice/photo/file/video/DM): при переполнении по
  count/bytes/per-recipient первыми удаляются служебные и автоматические
  сообщения; новое служебное при полной очереди людей удаляется само.
  После успешной передачи транспорту ожидание ACK имеет отдельный более
  мягкий таймаут `record_ack_timeout`: 5→10→20→40→80→160→300 секунд.
  Для каждого исходящего сообщения `DeliveryRegistry` хранит снимок целевых
  получателей (`delivery_requirements`): групповой контент — все действующие
  участники кроме себя, DM — партнёр, одиночная группа не ждёт ACK. Из outbox
  сообщение удаляется только после Delivered/Read ACK от всех целей; read-ACK
  сохраняет производный статус READ в Storage. Посторонний ACK не закрывает
  требование. При изменении состава `prune_required_peers` убирает ушедшего
  из ожиданий и освобождает outbox, если ждать больше некого. `drain`
  применяет TTL очереди 7 дней через `drop_expired` с явным событием и
  очищает требования. Терминальная локальная ошибка имеет статус
  `DeliveryStatus::Failed` (код 3 в Storage/DirectMessageStore, UI «!»):
  сообщение, вытесненное из очереди или истёкшее по TTL, помечается Failed;
  временные ошибки не терминальны — запись остаётся Sent до повтора/ACK.
  Локальные стадии: `Queued` (код 4, «…», в очереди) → `Sending`
  (код 5, «↗», транспорт передаёт) → `Sent` («✓», транспорт принял,
  ждём ACK) → `Delivered` («✓✓» — есть подтверждение доставки) → `Read`
  (акцентные «✓✓» — есть подтверждение прочтения); ошибка транспорта возвращает Queued с backoff, Delivered/Read
  никогда не понижаются. **AEAD-аудит пользовательского трафика:** все
  реализованные пользовательские типы шифруются: групповые TEXT/VOICE/PHOTO/
  FILE/SHORT_VIDEO/REACTION/DELIVERY_ACK — sender key AEAD + подпись автора;
  DIRECT — парный AEAD; нет открытого fallback. `SenderKeyDistribution`
  защищён ML-KEM-обёрткой/подписью, `DAG_SYNC` и `PUBLIC_KEY_EXCHANGE` —
  подписанные bootstrap/control без AEAD (публичные ключи/события DAG,
  необходимы до появления ключей); EPOCH_SECRET/GROUP_KEY_ROTATE не
  обрабатываются. Неподдерживаемые игровые/плагинные типы не отправляются.
  Повторный ACK реализован
  по локальному факту сохранённого входящего (`Storage.has_incoming` /
  `DirectMessageStore.has_message`): он работает даже после очистки старого
  sender key, когда повтор уже нельзя расшифровать. Проверка на устройствах
  отложена.
- **Транспортно-зависимые повторы (согласованное направление, ещё не
  реализовано):** сообщение в outbox отделяется от попыток по каналам.
  Отсутствие маршрута — parking без расхода попыток; BLE/Wi-Fi Direct
  используют быстрый локальный backoff, прямой WSS — более длинный backoff с
  jitter и пробуждением по presence/сети, mailbox после принятия не
  повторяется (ждём end-to-end ACK/истечения TTL), GRM пытается только в
  окнах расписания. Нужны персистентный журнал попыток по маршрутам,
  `DeliveryPolicy` на канал и события presence/GRM/foreground; см. §5.3.
- **Что остаётся до готовности этапа 17:** проверка полного сценария на
  устройствах
  (создание→вход по QR сразу→обмен сообщениями→leave/rejoin→ротация).
  CI зелёный, но это не заменяет устройственную проверку.

### 5.3 Транспортно-зависимый планировщик доставки (проект)

- Outbox хранит намерение отправить; общий статус сообщения отделён от
  попыток конкретного маршрута.
- Состояния: queued, in_flight, waiting_ack, parked_no_route,
  handed_to_mailbox, retry_scheduled, delivered, undelivered/expired.
- `DeliveryPolicy(route)` возвращает: park/no route, retry-after, wait ACK до
  срока, handed-off, terminal failure.
- События пробуждения: наступление таймера, запуск/смена транспорта,
  присутствие пира, открытие GRM-окна, возврат приложения, новая сеть.
- Ошибка транспорта локально: 2→4→…→300 с; ожидание ACK локально:
  5→10→…→300 с; всё с jitter. Прямой WSS: 15→30→60→120→300→900→1800→3600 с
  (стартовые значения, уточняются тестированием) и только при наличии
  сессии/присутствия. GRM: ограниченные попытки внутри окна и следующее окно,
  без фонового долбления. Mailbox: после принятия — никаких повторных
  submit, ожидание доставки/истечения срока.
- Время без маршрута не увеличивает attempt_count. TTL сообщения ограничивает
  все попытки; истечение — явное событие/undelivered. Статус «ждёт маршрут»
  не показывается как ошибка.

### 5.4 BLE + Wi‑Fi Direct вертикальный срез (этап 4, код/CI завершены; device-проверка отложена)

- **BLE:** `BleTransport` ведёт последовательную очередь GATT write и ждёт
  `onCharacteristicWrite`/`onNotificationSent`; кадр режется по negotiated
  MTU, следующий пишется только после callback. Клиент использует
  WRITE_TYPE_DEFAULT и ждёт CCCD; GATT-сервер отвечает на write/descriptor
  запросы, принимает подписки централов и умеет отправлять уведомления
  (TX), а не только принимать RX. У каждого peer свой `BleFraming`, буфер
  очищается при disconnect. Для уведомлений GATT-сервера используется
  безопасный MTU 23 (MTU согласован только с client-соединением).
  `isRunning` истинно только при живом канале;
  `send` рассылает кадры GATT-клиенту и всем подписанным централам, агрегируя
  результат (onSuccess после всех попыток при хотя бы одной успешной записи).
  Сканирование идёт окнами 10 с с паузой 5 с и возобновляется после обрыва;
  `start/stop` идемпотентны.
- **Wi‑Fi Direct (Qwen4, проверено lead):** зарегистрирован и снимается
  BroadcastReceiver (API33 flags), discovery→connect→connection info→TCP
  цикл замкнут; пул peer-сокетов покрывает исходящие к group owner и
  входящие accept; отправка сериализована и рассылает во все живые сокеты;
  приём читает 4-байтовый LE-заголовок и payload через `WifiDirectFraming`
  (fragmented/coalesced TCP), допускает payload до 64 МБ (видео ≤50 МБ); `isRunning`
  только после живого TCP; onSuccess будит outbox при каждом переходе пула
  сокетов из пустого в непустой (первое подключение и reconnect после обрыва).
  Обнаружение — DNS-SD Wi‑Fi Direct: локальный сервис `_roy-v1._tcp` (instance
  `Roy`, TXT `v=1`) и `WifiP2pDnsSdServiceRequest`; подключение только по
  callback совместимого сервиса. Старое автоподключение к первому
  `requestPeers`-удалено; service request/локальный сервис снимаются в stop.
- **Интеграция:** MainActivity на API33+ запрашивает NEARBY_WIFI_DEVICES, а
  на API≤32 — ACCESS_FINE_LOCATION; manifest разрешает BLUETOOTH_SCAN с
  neverForLocation и FINE_LOCATION maxSdk32. Входящие байты обоих транспортов
  маршалятся в main thread перед `ChatState.onIncoming`.
- **Многопрыжковый relay:** после успешной расшифровки/проверки подписи
  нового сообщения (групповой контент, реакции, DeliveryAck) узел кладёт
  исходный шифртекст в outbox и рассылает соседям без повторного шифрования.
  Идентификатор не меняется; Dedup не даёт пересылать одно сообщение дважды
  и обрывает циклы; собственное эхо не сохраняется как входящее. Relay-копии
  не требуют ACK от этой стороны (ACK адресованы оригинальному отправителю).
  `PUBLIC_KEY_EXCHANGE` relay-ится только после проверки привязки X25519 к
  group peer_id и успешного сохранения. `SENDER_KEY_DISTRIBUTION` транзитный
  узел не расшифровывает (она зашита под ML-KEM получателя), но перед relay
  проверяет подпись отправителя, group_id, epoch, активность sender/recipient.
  `DAG_SYNC` также multi-hop: новая версия `build_signed_dag_sync_message`
  подписывает Ed25519+ML‑DSA канонические `id/sender/recipient`, `group_id`,
  `event_ids`, `events`, `requested_event_ids` (домен `roy-dag-sync-v1`).
  Получатель сначала проверяет гибридную подпись по ключам автора, затем
  обрабатывает, запоминает Dedup и пересылает исходный JSON дальше. Старый
  неподписанный `parse_dag_sync` поддерживается только как разбор формата, но
  приложение такое сообщение не принимает и не relay-ит. Если ключ автора ещё
  не пришёл, сообщение не помечается seen и может быть доставлено повторно.
- **Диагностика на устройстве:** Настройки → «Журнал диагностики» открывают
  живой (обновление 0.5 с) прокручиваемый monospace-журнал с кнопками
  «Копировать журнал» и «Очистить». Кольцевой буфер на 800 записей хранится в
  памяти и дублируется в приватный файл до 256 КБ (переживает рестарт).
  `DiagLog` пишет и в logcat, и в журнал; события BLE/Wi‑Fi Direct/маршрута
  drain, ошибок, retry, ACK и relay фиксируются без ключей, паролей,
  открытого текста и payload; MAC-адреса редактируются. Журнал не является
  криптографическим аудитом и не содержит секретов.
- **Ещё не проверено на устройствах и не готово:** нужен реальный прогон
  BLE↔BLE и Wi‑Fi Direct↔Wi‑Fi Direct на двух телефонах; relay контента/ACK
  есть; PK exchange, SenderKeyDistribution, DAG_SYNC и контент/ACK имеют
  multi-hop relay, но bootstrap через >1 hop на реальных устройствах не
  проверен; presence
  будит outbox при появлении/возобновлении канала BLE/Wi-Fi Direct, но
  адаптивных окон сканирования кроме фиксированных 10с/5с нет;
  DNS-SD заменил выбор произвольного пира, но поведение конкретных прошивок
  Android не проверено. Доступная чистая логика `BleFraming`,
  `WifiDirectFraming` и `DiagnosticsLog` покрыта JUnit-тестами (разбиение по
  MTU, сборка, многокадровые сообщения, битый кадр/reset; little-endian длина,
  границы размера, фрагментированный и склеенный TCP, обрезанный кадр;
  MAC-редактирование, ring 800, очистка; Rust signed DAG sync roundtrip,
  проверка чужого ключа и отклонение подделки); CI запускает
  `testDebugUnitTest`. Последний проверенный CI на `2ae8ffd` зелёный
  (Rust, supply chain, Android unit tests, debug и signed release).

### 5.5 Защищённый интернет-транспорт WSS (этап 5, в работе)

- Начат чистый транспортный слой `core/src/internet.rs` без сетевого I/O и
  без подмены TLS. `parse_wss_endpoint` fail-closed принимает только
  `wss://` с публичным multi-label DNS-именем; `ws://`, userinfo, query/
  fragment, localhost, IP-literal и битые порты отклоняются.
- `pad_internet_frame`/`unpad_internet_frame` выравнивают payload в корзины
  1К/4К/16К/64К/256К: `[length:u32 LE][payload][random padding]`. Это
  скрывает размер от внешнего DPI, но не является защитой метаданных от
  релея (она относится к этапу sealed sender/mailbox).
- `wss_retry_delay_ms` задаёт прямой WSS-backoff 15→30→60→120→300→900→
  1800→3600 с и ±20% jitter; без известной сессии возвращает None —
  сообщение должно парковаться без расхода попытки.
- Для DPI-профиля §14.4 добавлен `wss_send_jitter_ms(sample)`: равномерная
  задержка 50–500 мс перед отправкой уже готового padded-кадра. Android
  `WssTransport` применяет её в отдельном daemon-scheduler; `onSuccess`
  приходит в main только после фактической передачи кадра в OkHttp.
  `wss_keepalive_interval_ms(sample)` задаёт случайный интервал прикладного
  heartbeat 20–45 с вместо фиксированного ping. OkHttp ping отключён;
  Android шлёт padded `ping` с 16-байтным nonce, relay отвечает padded
  `pong` с тем же nonce. Если pong не пришёл за 15 с, сессия считается
  затруднённой/троттлинг-подобной, отменяется и больше не `isRunning`.
  Серверный integration-тест проверяет ping/pong. Это меры traffic shaping
  и грубой детекции тихого обрыва, а не полная DPI-маскировка: браузерный
  TLS-отпечаток и ротация нескольких релеев ещё не реализованы.
- Исследование Cronet для браузерного TLS-отпечатка: официальный
  `CronetEngine` предоставляет UrlRequest/HTTP API и не поддерживает
  WebSocket; OkHttp Cronet transport также явно документирует отсутствие
  WebSocket. Простая замена TLS-стека на Cronet под наш WSS не подходит.
  Для §14.4 нужен отдельный потоковый TLS-клиент с настраиваемым ClientHello
  (uTLS-подобный) или подтверждённый браузерный WebSocket-стек; текущий
  OkHttp остаётся защищённым TLS-транспортом, но не считается полной
  DPI-маскировкой.
- Добавлены аддитивные `Route::Wss` и `TransportAvailability.internet_wss`.
  High-контент (текст/голос) идёт через WSS только при отсутствии BLE и
  Wi‑Fi Direct; видео через WSS пока не отправляется (нужен chunking).
  В Android `internetWss` пока false: реального WSS-транспорта ещё нет.
- `PersistentOutbox` получил таблицу `route_attempts` с независимым
  WSS-attempt_count/next_attempt_at, jitter-backoff через
  `wss_retry_delay_ms`, `clear_route_attempts` и каскадным удалением при
  удалении outbox-записи. Глобальный mesh-backoff не расходуется WSS-ошибкой;
  интеграция с `drain` будет после появления WSS-клиента.
- Для будущего релея добавлен challenge-response: устройство подписывает
  Ed25519+ML‑DSA материал `roy-relay-auth-v1 || len(host) LE16 || host ||
  server_nonce` (nonce 16–64 байта); сервер проверяет обе подписи по
  публичным ключам. `relay_topic_id` выводит 128-битный URL-safe topic из
  SHA‑256 с доменным разделением; релей не видит исходный group_id, а
  участники одной группы получают одинаковый topic. Проверено Rust-тестами:
  чужой host/nonce/ключ и испорченная подпись отклоняются.
- Добавлен отдельный crate `relay/` (бинарь `roy-relay`): TLS здесь не
  подменяется — сервис слушает **только loopback** (не-loopback адрес
  отклоняется), а публичный TLS завершает существующий Nginx по WSS.
  После TCP/WebSocket сервер отправляет challenge, за 10 секунд требует
  auth proof Ed25519+ML‑DSA, сверяет device_id с X25519 и только затем
  принимает padded-команды subscribe/unsubscribe/publish. Topic — 128-битный
  непрозрачный id; сервер пересылает только шифрованный payload
  подписчикам того же topic, исключая отправителя, и не расшифровывает roy
  message. Hub не хранит offline-сообщения (mailbox — следующий этап).
  В `relay` есть unit-тесты topic/hub/loopback; CI job проверяет fmt, clippy
  и tests. Сервер на `aikeybot.ru` ещё не развёрнут и Nginx не изменялся.
- В relay добавлен реальный async integration-тест через TCP/WebSocket:
  два клиента проходят challenge → Ed25519+ML‑DSA auth → subscribe;
  publisher отправляет padded binary publish, subscriber получает padded
  message с тем же opaque topic и payload. На одно соединение действует
  token bucket: burst 100 команд, пополнение 50/с; превышение закрывает
  соединение. Тест token bucket проверяет burst/refill.
- Android-клиент `WssTransport` реализован на OkHttp 4.12: только `wss://`
  после `parse_wss_endpoint`, системная проверка CA Android, без отключения
  TLS и без автоматических redirect'ов. После challenge подписывает nonce
  Ed25519+ML‑DSA через `sign_relay_auth`, отправляет только публичные ключи и
  proof (device_id = hex X25519), затем переходит на padded-бинарные кадры.
  Подписка ограничена topic открытого группового чата и собственным DM-topic;
  `send` выводит topic из recipient зашифрованного roy-сообщения, публикует
  base64 payload, входящие отдаёт в `ChatState.onIncoming`. Ошибки WSS не
  откатываются на `ws://` или самоподписанный TLS.
  `ChatState.drain` выбирает Route::Wss только при отсутствии BLE/Wi‑Fi Direct
  и только при `isRunning()` (аутентифицированная сессия); иначе паркует без
  списания попытки. При ошибке WSS `drain` вызывает `record_wss_failure`
  (15…3600 с/jitter) вместо mesh `record_send_failure`; после принятия WSS
  кадра сбрасывает только WSS route_attempts.
  `next_to_send_for_availability` и `next_retry_at_for_availability` в
  `PersistentOutbox` выбирают сообщение и ближайший таймер с учётом
  доступности BLE/Wi‑Fi Direct/WSS. Отложенный WSS-срок хранится в SQLite и
  учитывается после рестарта; если раньше появляется BLE/Wi‑Fi Direct,
  сообщение может уйти через mesh, не дожидаясь WSS-задержки. Сообщение без
  доступного маршрута паркуется без таймера и без расхода попытки.
  `ROY_RELAY_URLS` пока пустой список: транспорт не стартует и не
  создаёт сетевой шум до развёртывания. E2E WSS↔relay на устройствах ещё не
  проверялся.
- `parse_wss_relay_list` принимает 1–16 WSS endpoint, отклоняет весь список
  при любом невалидном элементе и удаляет дубликаты host/port/path.
  `WssTransport` при обрыве/ошибке heartbeat/auth переключается на следующий
  endpoint и переподключается по WSS-расписанию 15…3600 с с jitter; старые
  callback'и игнорируются по identity сокета, успешная auth обнуляет счётчик
  попыток. Это реализует автоматическое переключение списка релеев, но
  реальный список ещё не задан и поведение на сети не проверено.
- Согласно spec §5.3 и §24 интернет-доставка не сводится к одному серверу:
  предусмотрены совместимый mailbox-релей (Nostr-релей или аналог) и
  GRM-rendezvous-профили: пул Nostr-релеев (подписанные события/NIP-59),
  DHT-rendezvous на BitTorrent DHT/libp2p namespace и шифрованные dead drops
  (email/IPFS/pastebin) с TTL; выбор механизма — по секрету группы и эпохе.
  Текущий срез строит базовый WSS-канал к собственному релею
  (`aikeybot.ru`, wildcard-поддомены) и не должен исключать эти механизмы:
  транспортный интерфейс и список релеев будут расширяемыми, а mesh остаётся
  независимым от интернета. Nostr/DHT/dead drops — отдельные последующие
  срезы этапа 6+.
- **Пока не реализовано:** реальный WSS-клиент/TLS, сервер-релей, выбор
  WSS-маршрута в `drain`, presence получателя, детекция тихого троттлинга,
  динамический список релеев и fallback-цепочка §14. Аудит Qwen4 подтвердил,
  что `gateway` сейчас жёстко false; `drain` при Route::Wss паркует сообщение.
- CI на `28babb9` зелёный: Rust core и отдельный Rust relay (fmt/clippy/tests),
  supply chain core и relay, Android unit tests, debug и signed release.
  Для relay добавлен отдельный job `Supply chain relay (audit + deny)`:
  cargo audit и cargo deny с тем же строгим deny.toml. Локальная зависимость
  `roy-core` закреплена версией `0.1.0` (path+version), поэтому правило
  wildcard не отключалось; audit и bans/licenses/sources прошли.
  Живой интернет-канал требует реального релея с валидным публичным
  сертификатом; самоподписанный сертификат или insecure fallback запрещены.

### 5.6 Первый запуск на устройстве и исправление UniFFI

- На Infinix X6837 (Android 13, XOS) первый debug APK падал при старте:
  `UniFFI zero-copy &[u8] requires a direct ByteBuffer` в
  `DirectMessageStore.open`.
- Причина — 57 вызовов `ByteBuffer.wrap` в Kotlin (heap buffer) для
  UniFFI-параметров `&[u8]`. Добавлен `directByteBuffer`, который создаёт
  `allocateDirect`, копирует байты и делает flip; заменены все 57 вызовов
  (ключи, подписи, DM, голос, membership, DAG). Это не только startup-фикс:
  без него упали бы последующие FFI-операции с байтами.
- `ed6c3b1` полностью зелёный в CI. После удаления старой установки (новая
  debug-подпись не совпала с прежней) APK установлен на Infinix, activity
  открылась и осталась foreground, crash buffer пуст, виден экран чатов.
  Проверен только запуск UI, не BLE/Wi‑Fi Direct и не доставка.
- На устройстве диагностика показала `addLocalService failed: 0` и
  `DNS-SD discovery failed: 0` для Wi‑Fi Direct; это отдельный следующий
  дефект. После анализа instance name приведён к официальному Android-примеру
  `_roy` (service type `_roy-v1._tcp` не менялся), а generic reason 0 теперь
  логируется как `ERROR` с расшифровкой `P2P_UNSUPPORTED/BUSY/
  NO_SERVICE_REQUESTS`. Commit dbde632, полный CI зелёный; на устройстве
  перепроверки ещё не было. На снимке экрана кнопка «Создать группу»
  переносилась по буквам;
  заголовок чатов переделан: настройки в строке заголовка, две кнопки ниже
  на всю ширину с weight 1 и двумя строками. CI на `7018c8c` зелёный; на
  телефоне новый layout ещё не перепроверялся.

### 5.7 Развёртывание релея на VPS

- `relay.aikeybot.ru` и apex `aikeybot.ru` резолвятся в `152.228.115.141`;
  SSH-алиас `newvps` работает. На хосте порты 80/443 занимает Docker-контейнер
  `npm` (Nginx Proxy Manager) с чужими проектами. Системный Nginx не
  затрагивался; все изменения изолированы в Roy и NPM API.
- Перед изменениями сделана защищённая копия
  `/home/deploy/backups/roy-relay-20261224T204434Z` (NPM data + compose);
  отдельная копия SQLite снята непосредственно перед сменой admin password.
  Доступ к NPM восстановлен сменой bcrypt hash администратора; новый пароль
  передан пользователю отдельно и в документации/репозитории не хранится.
- Попытка компилировать Rust прямо на общем VPS вызвала load average ~51 и
  SSH-таймауты; сборка остановлена, чужие контейнеры не менялись. Позже
  Docker-образ собирается в CI job `Relay Docker image` (`CARGO_BUILD_JOBS=2`,
  multi-stage non-root, read-only rootfs, cap_drop ALL) и выкладывается
  artifact `roy-relay-image`; на VPS он загружается через `docker load`.
- `/home/deploy/apps/roy/docker-compose.yml` запускает `roy-relay:latest`
  только в внешней сети `proxy`, без публикации порта на хост; внутренний
  `0.0.0.0:8787` разрешён явным `--behind-reverse-proxy`, TLS завершает NPM.
  Контейнер `roy-relay` работает; публичный plain HTTP больше не даёт 502:
  обычный `GET https://relay.aikeybot.ru/` возвращает нейтральную HTML-200,
  без названия Roy; активное сканирование WebSocket без auth получает только
  challenge. `curl` подтвердил TLS verify=0 и WebSocket 101 Switching
  Protocols через NPM.
- В NPM добавлен только отдельный proxy host id2
  `relay.aikeybot.ru -> roy-relay:8787`, websocket_upgrade=true, ssl_forced,
  http2_support; собственный сертификат Let’s Encrypt id4
  (`relay.aikeybot.ru`) выпущен 2026-12-24, истекает 2027-03-24. Существующий
  proxy host `aikeybot.ru` (id1, cert id2) и сертификат www (id3) не
  изменялись.
- В Android `ROY_RELAY_URLS` теперь содержит
  `wss://relay.aikeybot.ru/roy`. Проверены публичный TLS и WebSocket upgrade;
  полноценный E2E с Android challenge-response/publish через интернет ещё не
  выполнялся (устройство отключено от отладки). Не заявлять E2E проверенным.
- Диагностическая загрузка использует тот же HTTPS-домен, но не публичную
  форму: приложение подписывает Ed25519+ML-DSA материал
  `roy-diagnostics-upload-v1 || timestamp || SHA256(log) || device_id || nonce16`
  и отправляет JSON POST на `/api/diagnostics`; TLS/CA системные. Relay
  принимает только `X-Forwarded-Proto: https`, проверяет self-certifying
  device_id и обе подписи, свежесть timestamp ±300 с, одноразовый nonce,
  лимит лога 64 КБ, глобально 60 загрузок/час и 10 с устройства/час.
  Файлы пишутся в `/home/deploy/apps/roy/uploads` (UID10001, mode700 bind
  volume) с TTL 7 суток; публичного чтения/листинга логов нет — разработчик
  забирает их по SSH. Rust integration-тест отправляет валидный HTTP-запрос
  через `handle_connection`, проверяет 200 и содержимое сохранённого файла.
- Нейтральная HTML-страница заменена на небольшую статическую страницу
  статуса с обычной разметкой/стилями, без названия Roy. Она не содержит
  формы загрузки и не раскрывает `/api/diagnostics`.
- У статической страницы есть нормальные маршруты: `/`/`/index.html` → 200
  HTML, `/robots.txt` → 200 text/plain, `/favicon.svg` → 200 SVG,
  неизвестные пути → 404, HEAD без body, POST → 405. Обновлённый CI-образ
  загружен на VPS; публично проверены root 200, robots, 404, отказ
  неподписанного upload 400 и WebSocket 101.
- В Android диалог «Журнал диагностики» получил кнопку «Отправить
  диагностику» с состояниями отправки, ID принятой загрузки или ошибки.
  Это добавлено в CI 55631e2; на реальном телефоне ещё не проверено.
- Независимый E2E выполнен с локального Windows-компьютера (портативный
  Node 26.13.0 вне репозитория; built-in WebSocket + WebCrypto/ML-DSA-65),
  то есть по настоящему внешнему сетевому пути до VPS. Одиночный пробник
  прошёл `wss://relay.aikeybot.ru/roy`: `AUTH_OK → PONG_OK → SUBSCRIBED →
  PUBLISHED_OK`; `delivered=0`, потому что подписчик один.
- С того же внешнего компьютера подписанный HTTPS upload получил `HTTP 200
  {"ok":true,"id":"..."}`; сохранённый файл имел mode600, UID10001 и точное
  содержимое. Пробный файл затем удалён. Пробники сохранены в `tools/probes/`
  для повторной проверки.
- Публичный two-client пробник подтвердил реальную доставку между двумя
  отдельными TLS/WebSocket соединениями: `AUTH_OK subscriber`, `AUTH_OK
  publisher`, `SUBSCRIBED`, `PUBLISHED_OK delivered=1`, `RECEIVED_OK bytes=35`,
  exit0 при запуске с того же внешнего Windows-компьютера. Получатель
  проверил совпадение opaque topic и payload. Это подтверждает реальную
  интернет-доставку через relay на боевом домене; Android-клиент в этом
  тесте не участвовал.

### 5.8 Фактическая проверка Android на Infinix X6837 (2026-12-25)

- После чистой установки обнаружены и исправлены реальные device‑дефекты:
  1. `Cipher.getInstance("AES/GCM/NoPadding", "AndroidKeyStore")` на Infinix
     бросал `NoSuchAlgorithmException`: AndroidKeyStore даёт неизвлекаемый
     ключ, но Cipher реализует системный JCE. Переход на провайдер по
     умолчанию (fix `ddb3618`) создал identity. До этого `identityKeyPair`
     был null, поэтому WSS не стартовал и кнопка отправки диагностики была
     скрыта (она намеренно требует ключ подписи).
  2. Четыре независимых LaunchedEffect одновременно запрашивали
     BLE/Wi‑Fi/микрофон/камеру; Android отклонял часть запросов
     (`Can request only one set of permissions at a time`). Теперь один
     `RequestMultiplePermissions`, а камера дозапрашивается по нажатию
     «Войти по QR» (fix `31ea734`/`b7a6bf7`). Нажатие открывает экран
     «Наведите камеру на QR‑код», Camera2 переходит в `OPEN`.
  3. Wi‑Fi Direct DNS‑SD после выдачи разрешений показывает
     `Local Roy service advertised`, `service request added`,
     `discovery started` (с `_roy` и читаемыми reason names). Раньше при
     невыданных разрешениях был generic `ERROR=0`; это не доказывает
     соединение с другим устройством.
- **WSS Android на устройстве:** после исправления identity журнал
  `roy-diagnostics.log` показал: `RoyWss connecting host=relay.aikeybot.ru
  port=443`, `TLS/WebSocket established`, `auth sent`, `authenticated`,
  `subscribe sent`, `subscription acknowledged`, `publish queued bytes=16384
  jitter=…`, `transport accepted`, `publish acknowledged`, затем
  `heartbeat sent`/`heartbeat acknowledged`. Это реальный OkHttp TLS с
  системным CA, challenge Ed25519+ML-DSA, padded кадры и relay на публичном
  домене. Не проверена доставка именно между двумя Android‑устройствами
  с ACK‑подтверждением (два внешних Node‑клиента проверены ранее).
- **Диагностика с Android:** кнопка «Отправить диагностику» появилась после
  создания identity; нажатие показало `Отправлено, ID: 35b3a2bd409b…`.
  На сервере найден файл `log-…-35b3a2bd409b….log` размером 2083 байта,
  mode `600`, UID 10001. После проверки тестовый файл удалён.
- **Реальное пользовательское TEXT‑сообщение:** через UI создана группа
  `RoyWssProbe` (локально, без второго участника), отправлено сообщение
  «WSS real device». Журнал: `RoyChat drain … type=TEXT`, `send …
  type=TEXT transport=wss ackRequired=false bytes=3528`, `publish queued
  bytes=16384 jitter=365ms`, `transport accepted`, `publish acknowledged`;
  в UI появился исходящий пузырь. Это подтверждает путь compose → outbox →
  шифрование → WSS relay для пользовательского текста. Доставка второму
  Android‑устройству и DELIVERY_ACK остаются отдельной проверкой.
- **Пересылка TEXT с Android внешнему клиенту:** внешний Node 26 на Windows
  подписался на topic `Vh3-XTbTDkfMgJgv6lRbzw`, вычисленный из group id
  `RoyWssProbe`. После отправки второго текста с Infinix устройство записало
  `send type=TEXT transport=wss bytes=3536 → publish acknowledged`, а внешний
  подписчик — `MESSAGE_RECEIVED topic=… bytes=3536`. Payload остался
  зашифрованным (ключей группы у Node нет). Это подтверждает реальную
  пересылку пользовательского зашифрованного TEXT через relay с Android на
  другой внешний WSS‑клиент; DELIVERY_ACK/второй Android всё ещё не проверены.
  Пробник: `tools/probes/device_topic_subscriber.js`.
- **Входящий WSS на Android:** тот же внешний Node‑клиент с `--reflect`
  получил Android‑TEXT `bytes=3532`, опубликовал этот зашифрованный payload
  обратно в topic и получил `REFLECT_PUBLISHED delivered=1`. Android‑устройство
  записало `RoyWss: message received bytes=3532`, после расшифровки —
  `RoyChat: own echo ignored`. Это подтверждает доставку внешнего relay‑кадра
  до Android и обработку loopback; это собственное эхо, а не валидное
  сообщение второго участника, поэтому DELIVERY_ACK ещё не проверен.
- Время в UI форматируется в локальной зоне устройства, а хранится/передаётся
  как Unix epoch seconds (UTC‑момент); разные TZ устройств и relay не меняют
  порядок/ACK. Исправлены старые UTC‑CHMM и зависший `SENDING` после WSS
  accept при отсутствии ACK‑пиров: теперь `SENT ✓` (commit `47788e2`, CI
  зелёный). Повторно установлено на Infinix: группа `RoyFixProbe`,
  сообщение «Status fixed check» показывает `17:28 ✓` при системном времени
  17:28; скриншот `roy-artifacts/device-roy-47788e2-sent-local-time.png`.
- **Ручной выбор транспорта (commit `4d9c6ba`):** в Chats/Chat/DM добавлен
  селектор AUTO/MESH/INTERNET с живыми точками: Mesh = BLE или Wi‑Fi Direct
  `isRunning()`, Internet = WSS `started && authenticated`. Выбор хранится
  в SharedPreferences (`transport_mode`, default AUTO) и маскирует
  недоступные маршруты в ChatState: MESH исключает WSS, INTERNET исключает
  mesh. Проверено на устройстве: после перезапуска с сохранённым MESH WSS
  подключился/auth прошёл, но исходящее не публиковалось; нажатие INTERNET
  сразу дало `drain → send transport=wss → publish acknowledged`. После
  проверки устройство возвращено в AUTO. Это реальное управление
  маршрутизацией, а не декоративный индикатор.
- Визуальная итерация: `199a2c6`/`13f99bc`/`4d9c6ba` — фон Monster Building
  (Yick Cheong, Hong Kong), холодный градиент, тонкая cyan‑сетка, mono
  метаданные и подписи. Фото/атрибуция в `docs/ASSET_CREDITS.md`.
  Скриншоты: `roy-artifacts/device-roy-4d9c6ba-transport.png` и др.
- **«Открыть группу» (commit `8069e70`):** главная кнопка и FAB‑меню теперь
  ведут не сразу в форму создания, а в `OpenGroupScreen` со списком
  сохранённых групп из `GroupVault.list_group_ids()` (новый Rust API,
  возвращает только id, без паролей/секретов; покрыт тестом). Вход — по тапу
  на прокручиваемую строку; внизу отдельные «Создать группу» и «Войти по QR».
  Экран создания возвращается назад в список. Проверено на Infinix:
  пустой список → создать `SavedListProbe` → вернуться → группа в списке →
тап открыл существующий чат без повторного пароля. Скриншот
`roy-artifacts/device-roy-8069e70-open-group-saved-list.png`. CI зелёный.
- **JNI wreq прототип (`2481f61`):** `libroy_wreq_jni.so` загружен в процесс
  Roy из debug‑приватного filesDir; logcat
  `nativeloader ... Load ... libroy_wreq_jni.so ... ok`, затем
  `RoyWreq native JNI probe: WREQ_AUTH_OK WREQ_PONG_OK WREQ_SUBSCRIBED
  WREQ_PUBLISHED_OK WREQ_PROBE_COMPLETE`. Штатный транспорт остаётся OkHttp;
  это экспериментальный debug‑trigger, не APK‑интеграция. Подробности —
  `docs/TLS_FINGERPRINT_RESEARCH.md` §9.
- **JNI упакован в debug APK (`882a8c2`):** CI‑job Android debug собирает
  wreq‑JNI и кладёт arm64 `libroy_wreq_jni.so`/`libc++_shared.so` в jniLibs.
  На Infinix nativeloader грузит их из `base.apk!/lib/arm64-v8a/…`, probe
  проходит полностью, writable‑warning исчез. APK ~36.5 MB debug.
  Production‑переключение OkHttp→wreq и все ABI ещё впереди.
- **JNI fingerprint (`f9c3c21`):** внутри процесса Roy измерен Chrome149:
  HTTP/2 h2, JA4 `t13d1516h2_8daaf6152771_d8a2da3f94cd`, Peetprint
  `1d4ffe9b0e34acac0bd883fa7f79d7b5`, UA Chrome/149. Совпало с host и
  standalone Android. На момент `f9c3c21` это был debug‑probe.
- **Штатный WSS переключён на wreq (`349256c`, упаковка `9477329`):**
  Rust JNI владеет общим Tokio runtime и streaming WebSocket‑сессиями;
  команды send/close неблокирующие, события читает `poll` по Condvar.
  Kotlin `WreqSocket` + поток `RoyWreqPoll` передают события в WssTransport;
  auth/heartbeat/reconnect/jitter/subscribe/publish сохранены в Kotlin.
  OkHttp WebSocket для WSS больше не используется, TLS‑профиль Chrome149
  применяется в настоящем канале. Job `wreq JNI all Android ABIs` собирает
  arm64-v8a/armeabi-v7a/x86/x86_64; библиотеки входят в debug и signed release.
  На Infinix проверены auth/subscribe/publish, heartbeat и реальный TEXT
  `Native wreq stream works` (bytes 3541, UI `✓`). Два Android/DELIVERY_ACK,
  стресс переподключения и остальные ABI на живых устройствах ещё не проверены.
- **Надёжность WSS/outbox по аудиту Qwen (в `227cae0`):**
  `WssTransport.PendingSend` имеет once‑callback и `stop()` завершает
  отложенные jitter‑отправки ошибкой (не залипает `transportSendInFlight`);
  scheduler пересоздаётся при повторном `start()`. Payload вне лимита relay
  `1..196500` байт (реальный предел JSON+base64 до padded-корзины 262144;
  relay‑лимит 196608 сам по себе недостижим) получает `PermanentSendException`
  → удаляется из outbox и показывается `FAILED`, без вечных `SENT`/ретраев.
  В Rust outbox добавлена
  отдельная колонка `ack_attempts` с безопасной миграцией: ACK‑расписание
  больше не наследует mesh‑`attempt_count`; тесты смешанных ошибок и миграции
  зелёные. `WssTransport.onStartSuccess` вызывается после каждой успешной
  re‑аутентификации, MainActivity делает `drain()` — парковка после возврата
  сети подхватывается. Два Android‑устройства ещё ждут полевого прогона.

## 6. Открытые вопросы

- ~~Связка ядро ↔ клиент: uniffi (UDL) + cargo-ndk, генерация Kotlin-биндингов в CI — подход по spec §2.2; требует настройки Gradle/CI.~~ **Решено**: uniffi proc-macros + rust-android-gradle, генерация биндингов при сборке (см. §2.1).
- ~~Реализация BLE-транспорта и store-and-forward поверх ядра (этап 1 MVP).~~ **Готово**: BLE-транспорт, очередь, дедупликация, хранилище (этап 1).
- Версии экшенов и инструментов фиксируются в CI и обновляются осознанно (deprecation-предупреждения отслеживаются).
- Хранение медиа-payload в SQLite: сейчас payload хранится как BLOB в `Storage`/`PersistentOutbox`; при росте объёмов — вынос в файловое хранилище со ссылкой в БД (этап 3).
