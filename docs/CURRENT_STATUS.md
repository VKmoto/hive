# Roy — фактическое состояние на 2026-12-25

Последний зелёный CI: `ccb9498` (все jobs success). Debug APK установлен на
Infinix X6837 A; копия для второго телефона лежит в Download как
`Roy-latest-debug.apk` (92 478 662 байта).

## Проверено на Infinix A
- Потоковый wreq/BoringSSL внутри процесса: TLS/auth/subscribe/publish,
  heartbeat/pong, реальный TEXT и PHOTO; JNI Chrome149 fingerprint.
- PHOTO: два больших исходника сжаты (82 602 и 130 197 Б), фото 979 354 Б
  (≤1,5 МБ) ушли без сжатия: 982 902 Б → 9 chunks; внешний Node собрал
  9/9 chunks и SHA-256 совпал. Отражение выявило баг resubscribe после
  reconnect — исправлено в `c87fdb7`; повторный device-прогон отражения
  после этого коммита ещё не выполнен.
- Корневой экран «Чаты» объединяет сохранённые группы (включая пустые) и
  историю/DM. Чат, открытый из списка, по системному Back возвращается в
  этот же список. Приветствие: две кнопки «Открыть группы» и «Войти по QR».
- UI-итерация 19f1c1c: 24 реакции сеткой, toggle тапом по чипу, без
  команды «убрать реакцию»; копирование текста; вставка по long-press поля
  (включая пустое); emoji picker 36; история остаётся над клавиатурой.
- Финальный `ccb9498` установлен, но его welcome/Back и общие обои ещё
  требуют ручного подтверждения после установки.

## Проверено после `32d7f16` (2026-12-26)
- Chunked WSS на Android завершён end-to-end: Android отправил PHOTO
  1 286 953 Б как 11 chunks; внешний Node собрал их (SHA-256 OK) и отразил
  все 11 полных кадров (`REFLECTED_CHUNKS=11 delivered=1`). Android записал
  11 `chunk received bytes=120052`, затем `message received bytes=1286953`
  и `own echo ignored`. Это доказывает reassembly на Android после
  исправления resubscribe; тестовый Node ранее ошибочно отражал тела без
  заголовков — исправлено в `device_topic_subscriber.js`.
- UI-контраст: возвращены насыщенные обои welcome с тёмными scrim, тёмная
  палитра Roy на фото-экранах, white/cyan подписи и обводки. Форма создания:
  постоянные белые метки сверху, поля 18dp `surfaceContainerHigh` с cyan
  focus, primary-кнопка всегда активна и валидирует по нажатию. Проверено
  скриншотами `device-roy-32d7f16-chats-dark.png` и
  `device-roy-32d7f16-create-dark.png`.

## Реализовано и покрыто CI-тестами, но не проверено полностью на устройстве
- Единые обои из `welcome_city.jpg` под всеми экранами кроме приветствия
  (`RoyWallpaper` в корне). Приветствие сохраняет исходное насыщенное фото.
- Welcome→Chats→Chat и Back-соглашение (`RoyNavigation.kt`,
  `RoyNavigationTest`): из чата в Чаты, из Чатов в Welcome, из Welcome в
  систему. В unit-тестах проверены переходы.
- Фото: до 10+/без фиксированного числа, общий лимит исходников 50 МиБ;
  ≤1,5 МБ без пережатия; больше — до 1600 px JPEG q90 с потолком ~840 КБ;
  подпись идёт первому фото как отдельная подпись в том же сообщении;
  полноэкранный просмотр фото по тапу.
- Очередь устройства увеличена 2 МиБ → 256 МиБ (spec v2.9 обновлена);
  `PersistentOutbox`/`Outbox` наследуют лимит.
- WSS chunking: до 64 МиБ, chunk 120 000 Б, SHA-256, сборка с проверкой
  digest, повторная отправка тем же digest. Маршрутизация фото/файлов:
  Wi‑Fi Direct → WSS → BLE.
- После reconnect очищаются серверные подписки и выполняется subscribe
  заново (исправлено `c87fdb7`).

## Ещё не проверено / ограничения
- DELIVERY_ACK между двумя Android и BLE-mesh — ждут второго телефона.
- Wi‑Fi Direct — отдельный прогон пользователя.
- Большое фото по WSS на втором устройстве (сборка отражённых chunks на
  Android после исправления resubscribe), а также все ABI кроме arm64 на
  живых устройствах.
- Сравнение реального ClientHello/заголовков WSS handshake с эталонным
  Chrome149 не выполнено; JA4/Peetprint — сильные, но не полные доказательства.
- Debug JNI probe/trigger (`roy_wreq_probe`, `roy_wreq_fingerprint`) остаются
  в debug-коде; release их не вызывает. Performance/батарея chunked-передачи
  и длительный reconnect-стресс не измерялись.

## Следующие этапы (по порядку)
1. Ручная приёмка `ccb9498`: Welcome→Открыть группы→Chat→Back×2, обои и
   контраст на всех экранах, отправка 840КБ-фото и сборка на Android после
   resubscribe-fix.
2. Двухтелефонная приёмка WSS: двусторонние TEXT/PHOTO, реальный
   DELIVERY_ACK, offline queue, restart, затем BLE-mesh.
3. Wi‑Fi Direct: фото/файлы, большие chunked-передачи, resume/потеря части,
   отмена, прогресс и лимит50МиБ на реальном втором устройстве.
4. Безопасность и эксплуатация: сравнение TLS/WSS handshake с Chrome149,
   убрать debug-only JNI-триггеры, проверить батарею/сеть/память при
   длительной передаче, обновить README и финальные отчёты.

## Этап 6 (§11.1 п.6, этап 3) — начат 2026-12-26
- Relay: `relay/src/mailbox.rs` — файловый durable mailbox только с
  непрозрачными шифрованными блобами; SHA-256 дедупликация, атомарная
  temp→fsync→rename запись, TTL 72 часа, лимиты 256 МиБ / 4096 записей на
  topic, payload ≤196 608 Б. `publish` сохраняет блоб; новый `subscribe`
  после ack получает накопленные сообщения. `published` ack сообщает
  `mailbox:true/false`. Volume `./mailbox:/data/mailbox` в compose.
- Клиент: SQLite outbox получил `mailbox_expires_at` и методы
  `mark_handed_to_mailbox` / `mailbox_expires_at`; `WssTransport` передаёт
  `mailbox:true` в `ChatState`. Для одиночных сообщений после подтверждения
  relay отправка ждёт 72 часа без повторного submit, затем становится
  `undelivered`. Для chunked-сообщений handoff пока НЕ включён (ack приходят
  по частям) — остаётся следующим пунктом.
- Тесты relay: roundtrip/reopen, дедупликация и порядок, TTL, интеграционный
  `publish → новый subscriber получает replay`, поле `mailbox=true`.
- Тесты core: mailbox handoff ждёт до expiry и не выбирается для resubmit.
- CI на `a0e00c1`: все jobs success, включая Android debug/release.
- НЕ проверено на устройстве/в production: новый relay с mailbox не
  развёрнут на VPS, телефон отключён; gateway-роль и автоматический маршрут
  Relay/mailbox, отчёт истечения TTL от relay, репликация mailbox, courier,
  клиентский аудит chunked handoff — ещё не реализованы.
- Позже в этапе 6: chunked `published` ack агрегируются FIFO-батчем по всем
  chunks и привязываются к `message.id`; mailbox handoff включён и для
  chunked. Живая аутентифицированная WSS-сессия автоматически выставляет
  `gateway=true`; `Route.Relay` (видео без Wi-Fi Direct) идёт через тот же
  защищённый chunked WSS/mailbox, ручного тумблера нет. Остаётся
  TTL-отчёт relay, репликация/courier и production/device-приёмка.
- Аудит mailbox: `put/fetch` сериализованы внутренним `Mutex` (устранена
  гонка двух одинаковых publish); добавлен глобальный предел 1 ГиБ /
  32 768 записей, просроченные блобы очищаются по всем topic при записи.
  Тесты: 8 параллельных publish одного блоба → одна запись; пустой и
  сверхлимитный payload отклоняются; глобальная очистка истёкших записей
  другого topic. Relay fmt+clippy+tests на `ab73b12` успешны.
- TTL теперь применяется и к неактивным topic: `Mailbox::prune_expired`
  вызывает глобальную очистку, relay запускает фоновый tokio-sweeper раз в
  час. Тест `background_sweep_expires_idle_topic` проверяет, что запись
  удаляется без последующих put/fetch. Relay job на `560b0f4` успешен.
  Отчёт/событие relay отправителю об истечении конкретного блоба ещё не
  реализованы (клиент использует локальный 72ч таймер outbox).

## Production-приёмка этапа 6 на Infinix (2026-12-26)
- Production relay обновлён образом из зелёного CI `ac51bf5`,
  sha256:d306b051e6f80c3149d8943715e06148aa9bfc6bbff1d13d2ec0d9e6dd2d46bf.
  Перед обновлением сохранён compose `/home/deploy/backups/roy-mailbox-20261226T063137Z`,
  старое image помечено `roy-relay:pre-mailbox`. Добавлен volume
  `/home/deploy/apps/roy/mailbox:/data/mailbox` (UID10001, mode700).
  Контейнер `running`, restarts=0.
- Публичный TLS/WSS two-client probe: AUTH_OK publisher/subscriber,
  PUBLISHED_OK delivered=1, RECEIVED_OK bytes=35.
- Свежий APK `ac51bf5` установлен fresh-install на Infinix
  (192.168.1.105:37979 на момент приёмки), разрешения выданы. В логах:
  TLS/WebSocket established -> auth -> authenticated -> subscription
  acknowledged -> `publish acknowledged; mailbox accepted`.
- В одночленной тестовой группе MailboxLive отправлен TEXT 3534 Б, когда
  внешний Node-подписчик был выключен. Relay сохранил блоб; поздний Node
  subscriber получил сохранённое сообщение.
- После force-stop и повторного открытия группы relay воспроизвёл DAG_SYNC
  4801 Б и TEXT 3534 Б; Android записал `message received bytes=4801`,
  `message received bytes=3534`, `own echo ignored`; текст в истории остался
  в одном экземпляре.
- PHOTO 1 286 949 Б отправлен через prod WSS chunked (11 chunks). Relay
  сохранил 10×120052 + 1×87001 Б непрозрачных данных. После reconnect
  Android получил 11 `chunk received`, собрал `message received
  bytes=1286949`, own echo ignored; фото в истории одно.
- Тестовые blobs после проверки удалены, mailbox снова пуст.
- НЕ проверено: реальный end-to-end DELIVERY_ACK и переход
  `handed_to_mailbox` у отправителя. Созданная на одном телефоне группа
  содержит только создателя, поэтому `awaitingAck=false`; для проверки нужен
  второй участник/телефон. Остаток этапа 6 (relay expiry report, репликация,
  courier) отложен по решению пользователя; далее — имена участников.

## После этапа 6: меню «Чатов» и начало имён/DM (2026-12-26)
- `Storage.clear_chat` удаляет историю только выбранного группового чата;
  `DirectMessageStore.clear_conversation` — только выбранного DM-собеседника.
  Core‑тесты проверяют, что другие чаты остаются; missing chat → 0.
- В «Чатах» long-press по строке открывает нижнее меню с «Очистить историю»
  (группы и DM). Для группы, где membership‑лог показывает, что self больше
  не участник, появляется «Удалить группу из списка»: снимаются credentials
  и локальная история, строка исчезает. Перед очисткой/удалением показывается
  подтверждение. Для активной группы удаления нет.
- **Исправление приватности (заменяет ошибочный ранний v3):** отображаемое
  имя НЕ передаётся в public-key-exchange и не хранится публично. v3 с
  открытым `display_name` удалён из core и Android; обмен ключами снова
  только v1/v2 без имени. Имя дописывается внутрь plaintext пользовательского
  сообщения (`SenderNameEnvelope`: magic `ROYNAME1`, u16 LE длина, UTF‑8 до
  64 байт) ДО AEAD: групповая отправка шифрует его sender key, DM — парным
  ключом. На получателе имя извлекается только после проверки подписи и
  успешной расшифровки; payload до записи/показа очищается от конверта.
  Сервер/relay/mailbox видят только зашифрованный блоб. Локальные имена
  участников сохраняются уже из расшифрованных сообщений для UI.
  Тесты Android: UTF‑8 name roundtrip, отсутствие name в plain payload,
  пустое/слишком длинное имя не встраивается.

### Завершение имён/DM и long-press меню в Android
- Android‑интеграция имён: локальный `ProfileStore` (SharedPreferences) хранит
  собственное имя, имя группового участника `group:chat:peer` и DM‑имя
  `dm:address`. В настройках «Ваше имя» (1–64 байта UTF‑8); оно попадает
  только внутрь шифруемых сообщений. Имена обновляются из расшифрованных
  групповых сообщений и DM. `PUBLIC_KEY_EXCHANGE` отправляет только v2-ключи.
- В «Чатах» DM‑строки показывают локально сохранённое имя вместо hex‑адреса,
  заголовок DM — тоже. В панели активных участников группы кнопка
  «Написать: имя» открывает первый DM‑диалог по полученному X25519‑ключу;
  если ключ ещё не получен, кнопка неактивна. Это не глобальный логин; DM
  адресуется ключом. Подлинность имени обеспечивается аутентификацией
  шифрованного сообщения (sender key signature / DM AEAD), а не публичной
  подписью в обмене ключами.
- Long‑press меню и все изменения имён/DM компилируются в Android.
  CI `2a11a5f`: **все jobs success** — Rust core/relay, supply chain,
  Relay Docker image, wreq JNI all ABI, Android debug и signed release.
- На устройстве новые меню/имена/DM пока НЕ проверялись: телефон отключён.
  Позже проверить: long‑press → подтверждение → изоляция истории; заполнить
  имена на двух устройствах → отправить сообщение → имя получено из
  расшифрованного payload → «Написать» → первый DM. Проверить, что в
  перехваченном/сохранённом relay блобе имени нет.

### Сообщение → «Написать в личку»
- По долгому нажатию на пользовательское входящее сообщение группы в том же
  меню есть «Написать в личку». Показывается только если DM-адрес автора
  уже известен из полученного X25519-ключа. Открывает существующую переписку
  либо пустой DM. Для своих/служебных сообщений пункт не показывается.

### Device-проверка шифрованного имени (2026-12-26 после CI `f541575`)
- Все CI jobs `f541575` успешны. APK из него установлен fresh-install на
  Infinix (`192.168.1.108:42745`), `/sdcard/Download/Roy-latest-debug.apk`
  обновлён (92 600 842 байта).
- В настройках задано уникальное имя `SecretAlice9`, fresh-install WSS прошёл
  TLS/WS → authenticated → subscribed → mailbox accepted.
- Создана группа `NamePrivacyTest`, отправлен TEXT
  `name-inside-sealed-message`: Android записал `send type=TEXT bytes=3565`,
  затем `publish acknowledged; mailbox accepted`.
- На production relay проверены реально сохранённые mailbox‑файлы:
  `grep -Ral SecretAlice9` → 0, `grep -Ral name-inside-sealed-message` → 0.
  Блоб TEXT занимает 3565 байт, то есть содержит зашифрованный конверт,
  а не открытое имя/текст. После проверки тестовые blobs удалены.
- На устройстве пункт «Написать в личку» в меню сообщения отдельно не
  проверялся из-за одночленной тестовой группы; компиляция и весь CI зелёные.

## Этап 7 (§11.1 п.7): начало медиа/видео
- Аудит: запись видео, лимиты ≤60 с / ≤50 МБ, шифрование и маршрутизация есть,
  но `SHORT_VIDEO` при показе падал в текстовую ветку и выводил raw bytes;
  `duration_ms` проверялся, но не сохранялся в payload.
- Core `media.rs`: payload видео теперь `ROYVID1\0` (8) + duration_ms u32 LE
  (4) + байты файла. Добавлены `ParsedVideoPayload` и `parse_video_payload`;
  проверяются magic/длина/лимиты. Тесты roundtrip длительности, повреждённый
  заголовок; старые лимиты размера/длительности сохранены.
- Android `ShortVideoBubble`: разбирает payload, показывает длительность,
  `MediaPlayer` с `MemoryMediaDataSource` читает уже расшифрованное видео из
  памяти (без temp-файла), кнопки Play/Pause, surface callback, освобождение
  ресурсов. `SHORT_VIDEO` больше не выводится как текст.
- CI `1ba1984`: все jobs success (Rust core/relay, supply chain, Relay Docker
  image, wreq JNI all ABI, Android debug/release). На реальном устройстве
  видео‑запись/отправка/приём/воспроизведение ещё НЕ проверялись.
- UI-замечание: `ChatsState.clearGroupHistory` теперь при membership‑выходе
  также удаляет credentials из `GroupVault`. Поэтому «Очистить историю» у
  вышедшей группы удаляет её сохранённое имя из «Чатов»; для активной группы
  история очищается без удаления группы. Текст подтверждения обновлён.
- SD-5 (локальные имена at-rest) — отдельный отложенный долг в
  `SECURITY_DEBT.md`, TODO в `ProfileStore.kt`.

### Этап 7: начало ядра модерации §25
- Добавлен `core/src/moderation.rs` с UniFFI-экспортами:
  `moderation_mechanism(member_count)` — 2–4 `None`, 5–7 `Majority`, 8+
  `ThreeJudges`;
  `moderation_timeout_ms` / `moderation_decision_rule` — голосование:
  мьют 30 мин, удаление 24 ч; суд трёх: мьют 30 мин, удаление 1 ч,
  fallback-таймауты голосования; порог большинства и кворум;
  `stacked_mute_until` — +1 ч от max(now, active_until), потолок 24 ч;
  `removal_ban_duration_ms` — 7 / 30 / 180 дней с потолком 180;
  `select_three_judges` — детерминированный SHA-256 порядок кандидатов,
  исключение истца/объекта/уже выбывших.
- Тесты: все границы размера, кворум 5/8, таймауты, стек мьюта и потолок,
  эскалация бана, детерминированность/уникальность судей и исключения.
  На `910b9d4` Rust core job (fmt + clippy + tests) успешен.
- Ещё НЕ реализовано: персистентный ModerationLedger/учёт лимитов
  инициатора/cooldown, подписанные DAG-события mute/unmute/ban и голоса
  новой модерации, таймеры/замена судьи/fallback, UI-метки и блокировка
  отправки сообщений замьюченному, capability-брокер, проверка при повторном
  входе. Это следующие рабочие шаги; device-проверка не выполнялась.

### Этап 7: DAG-события модерации
- `DagEventKind` расширен стабильными wire‑кодами:
  `ModerationRequest=6`, `ModerationVote=7`, `Mute=8`, `Unmute=9`, `Ban=10`;
  старые коды 0..5 не изменены. Неизвестные коды по‑прежнему отклоняются.
- В `moderation.rs` добавлены подписываемые JSON‑payload‑типы:
  `ModerationRequestPayload` (case_id, target, action, reason, salt),
  `ModerationVotePayload` (case_id, approve),
  `ModerationMutePayload` (case_id, target, until_ms, decided_by, reason),
  `ModerationUnmutePayload` (target, reason),
  `ModerationBanPayload` (case_id, target, until_ms, decided_by, reason).
  Для каждого есть UniFFI encode/decode; тест roundtrip всех пяти.
- Эти события входят в существующий DAG и подписываются/проверяются
  Ed25519+ML-DSA через `build_dag_event`; Android‑интеграция применения
  модерационных событий, ledger‑лимиты/cooldown и UI ещё НЕ сделаны.
- `8533d2a`: Rust core job fmt+clippy+tests успешен. Остальные jobs
  последнего полного прогона на момент записи ещё выполнялись; код Android
  не менялся после полного зелёного `1ba1984`.

### Этап 7: персистентный ModerationLedger
- В `moderation.rs` добавлен UniFFI-объект `ModerationLedger` (SQLite,
  таблица `moderation_cases`): `open(path)`, `begin_request(...)`,
  `finish_case(case_id, outcome, decided_at_ms)`, `prior_removals(group,target)`.
- `begin_request` атомарно проверяет границу размера, активное членство обоих
  участников, `initiator != target`, cooldown инициатора 1 час после
  rejected/expired, суточный лимит 3 мьюта / 1 удаление, cooldown против
  одного участника 30 минут для мьюта и 7 дней для удаления. При отказе дело
  не создаётся; при разрешении записывается открытое дело с mechanism.
- `prior_removals` считает только passed‑удаления — основа эскалации
  7/30/180 дней. `finish_case` принимает только passed/rejected/expired.
- Тесты: лимит 3 мьюта и запрет повторов, rejected → часовой cooldown,
  дневной лимит удаления и 7‑дневный target cooldown, prior_removals.
- `66e556c`: Rust core job fmt+clippy+tests успешен. Ещё не подключено:
  автоматическое создание/завершение дел из DAG, подсчёт голосов/решения,
  таймеры и замена судьи/fallback, применение мер к членству/отправке, UI,
  capability-брокер и device-проверка.

### Этап 7: голосование и решения ModerationLedger
- В ledger добавлены таблица `moderation_votes(case_id,voter,approve,created_at)`,
  поля `judges` и `member_count` (с миграциями), методы `assign_judges` и
  `record_vote(case_id, voter, approve, now_ms) -> ModerationTally`.
- Голос принимается только у открытого дела, не позднее timeout; для суда трёх
  голосовать могут только назначенные три судьи. Поздний голос переводит дело
  в `expired`.
- Majority: `approvals >= approvals_needed` и `approvals+rejections >= quorum`
  → `passed`; если оставшихся голосов недостаточно для порога → `rejected`.
  ThreeJudges: 2 из 3 и quorum 3; после двух отказов → `rejected`.
  Исход автоматически записывается в дело; повторный голос в закрытом деле
  отклоняется.
- Тесты: 3 голоса из 5 при пороге3 ждут четвёртого кворума; голос объекта
  запрещён; судьи только из назначенных; 2 из 3 после quorum → passed;
  отклонение финально; голос после timeout → expired.
- `c8bf1ea`: Rust core job fmt+clippy+tests успешен. Осталось: подключить
  запись/чтение голосов из подписанного DAG, автоматические таймеры,
  продление/замена судьи/fallback, применение мер к участникам/отправке, UI.

### Этап 7: активные ограничения ModerationLedger
- Добавлена таблица `moderation_sanctions(group_id,target,action,until_ms,reason)`
  и UniFFI‑enum `ModerationRestriction { None, Muted{until_ms}, Banned{until_ms} }`.
- `apply_mute` / `apply_ban` сохраняют срок и reason; повторная запись не
  укорачивает уже действующий until. `lift_mute` снимает активный мьют.
  `restriction(group,target,now)` возвращает активное ограничение, при этом
  бан имеет приоритет над мьютом, а истёкшие меры не ограничивают.
  `can_send(group,target,now)` истинен только при отсутствии ограничения.
- Тесты: активный мьют блокирует `can_send`; бан приоритетнее и действует до
  until; после истечения доступ возвращается; поднятие мьюта снимает запрет;
  более короткий повторный срок не уменьшает существующий.
- `53c4144`: Rust core job fmt+clippy+tests успешен. Эти методы пока не
  подключены к отправке сообщений/UI и к приёму подписанных DAG‑событий;
  автоматические таймеры, замена судьи/fallback и Android‑UI остаются
  следующими шагами.

### Этап 7: применение подписанных DAG-событий к ModerationLedger
- Добавлена таблица `moderation_applied_events(event_id PRIMARY KEY, applied_at)`;
  `apply_event(event, active_members, now_ms)` возвращает false для
  не‑модерационных и уже применённых event_id.
- `ModerationRequest`: берёт автора как инициатора, payload target/action/
  case_id, проходит `begin_request`; для 8+ автоматически выбирает трёх
  судей детерминированным SHA-256 по salt/case_id и назначает их.
- `ModerationVote`: применяет голос автора события через `record_vote`.
- `Mute`: требует, чтобы дело было passed, target/action/mechanism совпали с
  payload; затем `apply_mute`. `Ban`: аналогично passed removal → `apply_ban`.
- `Unmute`: снимает мьют. Автор любого модерационного события должен быть
  активным участником; подписи DAG проверяются вызывающим слоем.
- Тест: request → четыре approve голоса (majority) → Mute → проверка
  ограничения → Unmute; повтор request event_id проигнорирован.
- `b64e3af`: Rust core job fmt+clippy+tests успешен. Ещё НЕ подключено:
  вызов apply_event из Android ChatState после проверки подписи DAG,
  таймеры/продление/замена судьи/fallback, проверка can_send при отправке и
  в capability‑брокере, UI-метки, device‑проверка.

### Этап 7: Android-интеграция ModerationLedger
- MainActivity открывает `ModerationLedger` в `roy_moderation.db` и передаёт
  его в `rememberChatState`.
- `handleDagSync`: валидные события после проверки подписи вставляются в
  DagStore; после `applyPendingMembers()` для каждого принятого события
  вызывается `moderationLedger.applyEvent(event, members.value, nowMs)`.
  Ошибки/запрещённые ledger события игнорируются и не меняют права.
- Before enqueue пользовательского группового сообщения ChatState проверяет
  `moderationLedger.canSend(chatId, selfPeerId, nowMs)`; при false сообщение
  не ставится в outbox. Проверка пока покрывает путь enqueue; DM/reactions и
  уже поставленные в очередь сообщения, а также UI-метки ещё не обработаны.
- `882bda9`: полный CI success — Rust core/relay, supply chain, Relay Docker,
  wreq JNI all ABI, Android debug и signed release. На устройстве
  модерационные события/ограничения ещё НЕ проверялись.

### Этап 7: UI-статус и enforcement модерации в Android
- Ledger: `muted_until` / `banned_until` возвращают активный until.
  ChatState хранит `selfMutedUntilSec/selfBannedUntilSec`, обновляет их
  раз в секунду и после `apply_event`.
- В открытом чате показывается плашка «Вы замьючены до HH:mm» или
  «Вы удалены из группы до dd.MM HH:mm»; поле ввода, скрепка, emoji и
  отправка отключены. Начатую голосовую запись можно остановить.
- `enqueue` и drain: собственные пользовательские сообщения не ставятся в
  очередь и не уходят из уже стоящей очереди при активном ограничении.
  `sendReaction` также блокируется. DM и capability‑брокер пока вне этого
  пути.
- Коммит `5bc49a6`: полный CI `51948792646` success — Rust core/relay,
  supply chain, Relay Docker image, wreq JNI all ABI, Android debug и signed
  release. Device‑проверка не выполнялась (телефон отключён).

### Этап 7: создание запроса модерации из UI группы
- В панели активных участников группы 5+ у другого участника добавлены
  кнопки «Замьютить: имя» и «Запросить удаление: имя». Для 2–4 их нет.
- `ChatState.proposeModeration(action,target)` формирует подписанный
  `DagEventKind.MODERATION_REQUEST` с ModerationRequestPayload
  (case_id, target, action, reason, salt), применяет его к ledger и шлёт
  DAG sync. Ledger проверяет лимиты/создаёт дело; для 8+ применение
  автоматически назначает судей. При отказе ledger событие может остаться
  в DAG, но права не меняются; UI голосования/списка дел пока отсутствует.
- Коммит `ce5fbd3`: полный CI `51952203484` success — Rust core/relay,
  supply chain, Relay Docker image, wreq JNI all ABI, Android debug и signed
  release. На устройстве UI инициирования модерации ещё НЕ проверялся.

### Этап 7: открытые дела и голосование в UI
- Ledger получил `open_case_ids(group, now)` и миграцию `extended` для
  будущего продления суда. ChatState обновляет `moderationCaseIds` вместе
  со статусом ограничения; `castModerationVote(caseId, approve)` создаёт
  подписанный `MODERATION_VOTE`, применяет его к ledger, шлёт DAG sync и
  обновляет список.
- В `MembershipPanel` показываются открытые дела (короткий ID) с кнопками
  «За» и «Против». После closed исхода дело исчезает из списка.
- Первый Android-прогон `d0278f2` упал: UI‑блок случайно вставлен в
  `ReactionChips` (`state` не в области видимости). Исправление `347fcb3`
  переносит блок в `MembershipPanel`. CI `51957993849` для `347fcb3`
  completed success: Rust core/relay, supply chain, Relay Docker image,
  wreq JNI all ABI, Android debug и signed release. На устройстве UI
  голосования ещё не проверялся.

### Этап 7: таймеры модерации
- Ledger: `extend_judge_timeout` — одно продление после первого истечения
  срока суда трёх; `expire_overdue` — закрывает просроченные majority‑дела
  как expired; колонка extended уже была добавлена и теперь используется.
- Android секундный тик: вызывает `expire_overdue` и `extend_judge_timeout`
  для открытых судейских дел, затем перечитывает openCaseIds/ограничения.
- Тест `majority_expires_and_judge_timeout_extends_once`: большинство
  закрывается; суд получает ровно одно продление, повторное возвращает None,
  `expire_overdue` судейские дела не закрывает.
- Коммиты `bd9a807`, `d837fb5`, `c2a70cf`; CI `51961155009` полностью
  success — Rust core/relay, supply chain, Relay Docker, wreq JNI all ABI,
  Android debug и signed release. На устройстве не проверялось.
- НЕ сделано: fallback суда трёх на обычное голосование после второго
  таймаута, автоматическая замена судьи, capability‑брокер, device‑приёмка.

### Этап 7: замена судьи и fallback суда трёх
- Ledger: `case_judges(case_id)`; `replace_judge(case_id, absent_judge,
  active_members, salt, now_ms)` заменяет выбывшего судью после deadline,
  исключая истца, объект и действующих судей; возвращает нового судью.
  `fallback_to_majority(case_id, now_ms)` после второго истечения срока
  удаляет голоса судей, меняет mechanism на majority, сбрасывает extended и
  запускает новый срок обычного голосования.
- Android секундный тик вызывает `fallback_to_majority` для открытых
  судейских дел перед попыткой продления.
- Тест `judge_replacement_and_fallback_to_majority` подтверждает назначение
  судей, замену после deadline, отсутствие fallback до второго срока,
  переход в majority и отсутствие повторного fallback.
- Коммиты: `2247bbf`, `06cdfbd`, `1bf70de`, `c3f5f28`, `e6d0006`, `9dce938`,
  `2749c25`. CI `51966757050` полностью success — Rust core/relay, supply
  chain, Relay Docker image, wreq JNI all ABI, Android debug и signed release.
- На устройстве не проверялось. Capability‑брокер для плагинов остаётся
  отдельным пробелом; device‑приёмка не выполнена.

### Этап 7: уточнение границ по решению пользователя
- Групповой мьют/бан действует ТОЛЬКО в той группе, где выдан. DM и общение
  в других группах остаются доступны. Ранее добавленная групповая проверка
  в `sendDm` удалена; `ModerationCapability::DirectMessage` всегда разрешён
  в ledger. Это отменяет прежнее поведение «групповой мьют блокирует DM».
- Личный DM-бан теперь отдельный локальный механизм: в личном диалоге есть
  кнопка «Забанить лично» / «Разбанить лично». Список `dm_personally_blocked`
  хранится в SharedPreferences (`roy_preferences`), ключ — DM-адрес партнёра.
  Пока партнёр в списке, DmState не ставит исходящие DM, ChatState.sendDm
  возвращает false, а входящие DM от заблокированного отправителя
  отбрасываются до сохранения и ACK. Кнопка разблокирует в любой момент,
  история сообщений остаётся видимой, поле ввода отключено на время бана.
- Plugin-хост по решению пользователя НЕ реализуется; PluginAction остаётся
  ledger capability-gate для будущего хоста.
- Коммит `d829137`: полный CI `52145094159` completed success — Rust core
  (тест DirectMessage разрешён при мьюте), Rust relay, supply chain, Relay
  Docker image, wreq JNI all ABI, Android debug и signed release. На
  реальном устройстве новый DM-бан ещё не проверялся (телефон отключён).

### Инцидент Mesh-испытаний 27.12.2026: первичный разбор и исправления
- Симптомы: BLE-следов в логах нет (`availability.ble=false`); Wi-Fi Direct
  десятки раз получает `Connection failed: 2` и формирует группу лишь через
  минуты; TEXT уходит с `ackRequired=false`; получатель пишет
  `decrypt/verify failed`.
- Корневая причина BLE: отсутствовали `BLUETOOTH_ADVERTISE` в манифесте и
  runtime-запросе. `startServer` получал SecurityException, `failStart`
  молча сбрасывал running. Добавлены permission и логи причины отказа.
- Корневая причина Wi-Fi Direct: обе стороны симметрично вызывали
  `connect()` с `groupOwnerIntent=0`. Теперь инициатор детерминируется
  сравнением локального и удалённого P2P-адреса; только инициатор вызывает
  connect с intent=15 (group owner), отвечающая сторона ждёт. Добавлен
  cooldown после ошибки.
- Корневая причина пустого состава/отказа дешифровки: Wi-Fi Direct onSuccess
  вызывал только drain; публичные ключи и DAG-манифест ставились в очередь
  только при BLE/WSS onSuccess. В офлайн-сценарии без успешного WSS/BLE
  membership-события не синхронизировались, `members` был неполным,
  `ackRequired=false` и sender key не рассылался. Теперь WiFi onSuccess
  вызывает drain + sendPublicKeyExchange + sendDagManifest. Добавлены логи
  `dag manifest queued/build failed` для проверки следующего прогона.
- Коммит `be40f1f`; на момент записи CI ещё не завершён. Требуется повторное
  реальное испытание с новым APK и логами; текущий разбор не является
  device-приёмкой.
- `be40f1f`: CI `52150247604` completed success — Rust core/relay, supply
  chain, Relay Docker image, wreq JNI all ABI, Android debug и signed release.
  На Infinix X6837 (Android 13) старый debug удалён с данными по разрешению
  пользователя, установлен signed release (не debuggable), сетевые/аудио/
  camera runtime-разрешения выданы. Новый APK запущен; RoyBle сообщает
  `BLE start failed: Bluetooth is not enabled` (Bluetooth выключен на
  телефоне), Wi-Fi Direct: `Local P2P address learned=true`, local service
  advertised, DNS-SD discovery started. Повторный многоконтурный тест mesh
  пользователем ещё не выполнен; устройство доступно по adb.

### Инцидент 29.12.2026: DAG-манифест не попадал в очередь, BLE DATA_TOO_BIG, оба WiFi-responder
- Лог показал `dag manifest queue failed: UNIQUE constraint failed: outbox.id`.
  `nextMessageId()` был `msg-<unix-sec>-<messages.size>`; public key exchange
  и DAG manifest создавались в одну секунду при неизменной ленте и получали
  один ID. Манифест не ставился в очередь, membership не сходился,
  `ackRequired=false`, sender key не рассылался → decrypt failed. Исправлено:
  UUID в каждом `nextMessageId()`.
- `RoyBle: Advertising failed: 1` — ADVERTISE_FAILED_DATA_TOO_BIG: legacy
  advertisement содержал имя устройства + 128-bit UUID (>31 байт). Имя
  исключено из advertisement, остаётся UUID сервиса.
- Обе стороны WiFi Direct писали `Waiting as responder`: P2P-адреса не дали
  пригодного порядка. Роль теперь определяется сравнением одноразовых
  случайных role-token в DNS-SD TXT (`r`), которые обе стороны видят через
  TXT-listener. Ровно одна сторона вызывает connect (groupOwnerIntent=15).
- Коммит `d5b13df`; CI `52493911368` строится. После сборки release нужно
  установить поверх release `be40f1f` (та же подпись, данные сохраняются).
- `d5b13df`: CI `52493911368` completed success (Rust core/relay, supply
  chain, Relay Docker, wreq JNI, Android debug/release). Signed release
  установлен поверх на Infinix X6837 (`192.168.1.106:42439`) с сохранением
  данных, `lastUpdateTime=2026-12-29 13:07:53`; также скопирован в
  `/sdcard/Download/roy-mesh-d5b13df-release.apk`. Свежий лог после запуска:
  `RoyBle: Advertising started`, `RoyChat: dag manifest queued ... dropped=0`.
  Строка `events=0` на холодном старте относится к служебному `group-1`;
  при открытии реального чата LaunchedEffect заново вызывает
  applyPendingMembers/proposeOwnJoinIfNeeded/sendPublicKeyExchange/
  sendDagManifest уже для его chatId. Жене и сыну также нужно установить
  этот release (поверх их release той же подписью). Полный сценарий на
  нескольких телефонах после обновления ещё не перепроверен.

### Этап 7: закрытие долга §26 device identity (продолжение)
- `derive_group_peer_id` уже group-scoped (SHA-256 prefix v2 + length(group_id)
  + group_id + x25519_public); Android selfPeerId выводится из chatId и public
  key — устаревшее упоминание глобального peer_id в раннем тексте статуса
  относится к более ранней ревизии.
- `b7f542b`: JoinGroupState.join проверяет активные banned/muted с device
  peer_id (в миллисекундах) и возвращает JoinErrorKind.Restricted до создания
  vault/JOIN; главные участники в handleDagSync сначала применяют moderation
  events пакета, затем отклоняют JOIN забаненного/замьюченного device peer_id.
- Независимый Qwen-аудит §26 нашёл дыры, они закрываются в следующем коммите:
  секунды вместо мс (исправлено), ban не удалял из membership/кворума,
  замьюченный мог голосовать, passed remove не исключал из состава.
- MembershipLog: таблица `membership_exclusions(group_id,peer_id,until_ms)`,
  `exclude_banned`, `clear_expired_exclusions`; load_state/apply_pending
  исключают забаненного из members и кворума, новый JOIN забаненного не
  применяется до истечения until. Android applyPendingMembers синхронизирует
  активные ledger bans в exclusions и очищает истёкшие; Ban после REMOVE
  немедленно запускает обновление состава. Vote/moderation request от
  замьюченного/забаненного автора отклоняются; castModerationVote и
  voteMembership требуют isAllowedToSend. Core apply_event также проверяет
  отсутствие активной санкции у автора Request/Vote.
- Долг §26 дополняется тестами/CI и итоговым статусом; SD-5 по-прежнему
  отдельно отложен. После §26 начат этап 8: Qwen-помощник подготовил
  docs/PLUGIN_HOST_IPC_AUDIT.md (аудит и черновик IPC/capability-контракта).
- Уточнение exclusion: `membership_exclusions` хранит `cutoff_seq`; при
  активном бане JOIN отклоняется, после `until_ms` старые JOIN-события до
  cutoff никогда не восстанавливают членство — нужен новый JOIN по новому
  invite. `clear_expired_exclusions` сбрасывает until в 0, не удаляя cutoff.
  Rust-тест `banned_device_needs_new_join_after_exclusion_expires` подтверждает
  это. `muted_member_cannot_request_or_vote` подтверждает запрет Request/Vote
  при активном мьюте. Fail-closed при null moderationLedger добавлен в
  JoinGroupState и обработку JOIN. Core run52586662783 успешен на 7eedc04.
- Предложенный контракт этапа 8 зафиксирован в
  docs/PLUGIN_HOST_IPC_CONTRACT.md (статус: ожидает утверждения OQ-1…OQ-6;
  рекомендации: AIDL v1, ActivityView, без plugin vote в v1, отдельный APK
  process без isolatedProcess=true, DM локальный личный бан, int
  hostApiVersion). Android CI §26 на момент записи ещё в процессе.
- **§26 закрыт:** CI `52586662783` на `7eedc04` completed success — Rust
  core/relay, supply chain, Relay Docker, wreq JNI all ABI, Android debug и
  signed release. Подтверждено: group-scoped device peer_id, защита от
  повторного входа после бана/мьюта, исключение из membership/кворума,
  запрет голосования замьюченному, fail-closed при недоступном ledger.
  Device-приёмка по-прежнему не заявляется (телефоны отложены пользователем).
- Пользователь утвердил OQ-1=A (AIDL/Bound Service), OQ-3=A (плагин не
  голосует и не выбирается судьёй), OQ-4=A (отдельный процесс APK + Binder,
  без isolatedProcess=true), OQ-5=A (DM как есть, только личный локальный
  бан), OQ-6=A (hostApiVersion int, minHostVersion semver). OQ-2 (рендер)
  открыта: ActivityView отклонён как скрытый/system/test API; рекомендация
  исправлена на публичный SurfaceControlViewHost API30+; нужен выбор
  fallback для Android 10/API26–29. Контракт обновлён коммитом `f38c8a3`.
- Позже пользователь утвердил **OQ-2 = 2А**: `SurfaceControlViewHost` +
  `SurfacePackage` на Android 11+, на API 26–29 встроенный рендер явно
  недоступен. Также пользователь уточнил, что **основной канал плагинов —
  плагин ↔ плагин через Roy**, собственный тип сообщений; права `send` в чат и
  `sendDm` для него не нужны. В контракт добавлен раздел 2A: `PluginPeer`,
  broker `sendPlugin`, `onPluginMessage`, отдельный plugin-журнал, source
  plugin_id из аутентифицированного Binder-контекста, доставка только
  установленному целевому плагину с grant; групповой мьют в G блокирует
  исходящий sendPlugin в G, локальный plugin↔plugin и DM/другие группы — нет.
  В core зарезервирован `MessageType::PluginPeer` (стабильный wire-код 22,
  priority high), существующие коды не сдвинуты.
- Пользователь уточнил модель plugin↔plugin: это приватная игровая сессия
  конкретных людей, а НЕ группа и НЕ глобальная рассылка. Пригласить можно
  только человека из действующей общей группы или с реальной существующей
  DM-перепиской (личный DM-бан исключает путь). Roy сам показывает
  отфильтрованный picker, плагин не получает весь список контактов. После
  адресных приглашений только через разрешённую связь и согласия участников
  создаётся sessionId; `sendPlugin(sessionId,type,payload)` доставляет только
  принявшим участникам той же игры включая локальный плагин Алисы. Нет API
  invite-all/рассылки. Структурные приглашения в общую группу не
  отправляются; видимые send в выбранную группу/DM — отдельные опциональные
  capabilities. Контракт §2A/3/4/5 переписан под эту модель; из engine
  allowlist убран sendGameInvite. `MessageType::PluginPeer` wire 22 остаётся
  зарезервированным. Rust core `318fffb` успешен (272+ tests, including
  manifest validation); затем изменён allowlist + docs, требуется новый CI.
- Реализован `core/src/plugin_session.rs`: `PluginSessionStore` (SQLite)
  хранит приватные сессии plugin↔plugin. `create_session` фиксирует host
  (Алису), игру/plugin_id и приглашённых; приглашённые НЕ могут получать или
  отправлять до `accept_invite`; `decline_invite`, `import_invitation` для
  адресного приглашения на устройстве получателя (связь проверяет Android),
  `can_send`, `delivery_recipients` (только accepted), `close_session` только
  инициатором. Тесты: invited cannot participate until accept; declined cannot
  later accept; outsider rejected; imported invite needs local accept; closed
  session has no recipients; duplicate/self-invite rejected.
- Manifest allowlist убран sendGameInvite; Rust core `d396ff3` успешен на
  предыдущем срезе. PluginSessionStore: rustfmt `632ffd5`, Rust core
  `52597778148` успешен, включая все новые тесты сессий. Android-сборка
  PluginSessionStore ещё выполняется; полный CI ожидается.
- `core/src/plugin_relationship.rs`: `PluginContactEligibility` +
  `plugin_invite_bases` — переносимая политика, кого можно пригласить.
  Возвращает основания `SharedGroup{group_id}` (активная общая группа, Алиса
  там не в мьюте/бане) и/или `DirectMessage` (реальная DM-история). Личный
  DM-бан исключает приглашение целиком, даже при общей группе. Нет оснований →
  пустой список. Уточнение пользователя: приглашения доставляются ТОЛЬКО в
  DM; общая группа — лишь основание открыть DM. Если DM-треда нет, Roy
  создаёт его, приглашение — первое сообщение в DM; в группу не приходит.
- `core/src/plugin_trust.rs` + export `evaluate_plugin_signing`: строгая
  политика §17.4–17.5. Манифест-сертификат ОБЯЗАН совпасть с фактическим
  SHA-256 APK; собственный сертификат Roy → HostOwned; первый контакт →
  TrustOnFirstUse; совпадение с сохранённым → Pinned; смена ключа без
  явного согласия → KeyChangedBlocked, с явным allow_key_change →
  KeyChangedApproved. Невалидные/отсутствующие сертификаты отклоняются.
  Тесты покрывают все решения; в Android реестр будет вызывать эту функцию
  после PackageManager.
- `b8b5728` исправлен UniFFI wrapper trust на owned String/Option<String>;
  Rustfmt-ошибки core исправлены локально. Текущий push включает trust fmt,
  DM-only приглашения, rename `plugin_invite_bases/PluginInviteBasis` и
  усиление личного DM-бана; требуется следующий CI.
- `203f17f`: Rust core CI `52600633393` успешен (fmt/clippy/tests), Android
  для него ещё в long wreq на момент записи.
- Начата Android-часть этапа 8: `com.hive.messenger.plugin.PluginRegistry`
  (SharedPreferences `installed_plugins_v1`). Хранит проверенный паспорт,
  plugin_id/developer/repo, apkPath, сертификат и дату. До записи вызывает
  `parsePluginManifest`, `checkPluginManifestCompatible` (hostVersion 2.9.0,
  API1) и `evaluatePluginSigning`: TOFU требует confirmedFirstUse=true,
  смена ключа — отдельное allowKeyChange=true, иначе запись не меняется.
  `remove(pluginId)` удаляет запись; `installed/find/pinnedCertificate`.
  Фактическую подпись APK/установку и UI реестра ещё предстоит подключить.
- `core/src/plugin_peer.rs`: зарезервированный wire-конверт `PluginPeerEnvelope`
  (schema1) с kind Invite/Accept/Decline/Close/Data, session_id, source/target
  plugin_id, optional game_id, application_type, payload_base64 (≤1MiB).
  Invite требует game_id без application payload; Data требует app type и
  непустой payload без game_id; control kinds без payload. Экспортированы
  encode/decode; тесты roundtrip и отказов (unknown fields, bad base64,
  неверная schema, oversize, запрет payload в control). Это представление
  первого DM-приглашения и последующего plugin↔plugin трафика.
- Полный CI `52602023734` на `3fdc58d` completed success — Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug и signed
  release. Подтверждена компиляция `PluginRegistry` и всех новых
  UniFFI-биндингов plugin-типов. Следующий срез: DM-приглашение как первое
  сообщение/карточка, host-служба и capability broker; Device UI ещё не
  подключён/не проверялся. SD-5 остаётся отдельным отложенным долгом.
- Добавлен `encode_plugin_invite(session_id,plugin_id,game_id)` в
  plugin_peer.rs (source=target=game plugin_id; kind Invite, payload пустой);
  тест helper roundtrip. Android `PluginInviteDm`: magic `ROYPLUG1\n` +
  PluginPeer bytes, `parse(payload)` возвращает PluginPeerEnvelope только
  для валидного Invite. DmBubble распознаёт и показывает карточку
  «Приглашение в игру / Игра X · плагин Y» (RU/EN), обычный текст — как
  раньше. Пока это кодек/карточка, не полный UI принятия и не создание
  треда/отправка — следующие шаги. Rustfmt/core CI и Android будут запущены
  после commit.
- Android DM-отправка/приём приглашений: `ChatState.sendPluginPeerDm` и
  обобщённый `sendDmPayload` отправляют `PluginPeerEnvelope::Invite` тем же
  pairwise шифром/outbox/ACK, что DM, но с MessageType.PLUGIN_PEER (добавлен
  в ack-типы). `DmState.createPluginInviteDm(peerId,sessionId,pluginId,gameId)`
  создаёт/открывает DM-тред, сохраняет карточку как QUEUED и вызывает
  MainActivity-связку dmPluginInviteSender → ChatState. При неуспехе статус
  FAILED. Входящий PLUGIN_PEER: только для selfDmAddress, после личного
  DM-бана отбрасывается; расшифровывается pair-ключом; принимается только
  валидный Invite и только если есть существующая DM-история ИЛИ отправитель
  — участник текущей активной общей группы; затем сохраняется в DM и
  отправляется ACK. Не-Invite plugin data пока не маршрутизируется (ждёт
  host/broker). Host picker/создание сессии по accept и UI кнопок пока нет.
  Изменения ожидают CI.
- DmState wired with `PluginSessionStore` (roy_plugin_sessions.db in
  MainActivity). `PluginInviteDm.isInvite` проверяет именно kind Invite.
  Входящая карточка получила кнопки «Принять»/«Отклонить» (исходящая карточка
  Алисы без кнопок). DmState.acceptPluginInvite импортирует адресное
  приглашение в session store при первом нажатии и только затем переводит
  локального получателя в accepted; decline фиксирует declined. Повторное
  нажатие accept идемпотентно. Пока нет отправки accept/decline-ответа
  инициатору, host-picker, запуска plugin IPC и UI списка игр; ожидается CI.
- Добавлены `encode_plugin_accept`/`encode_plugin_decline` (control kind,
  source=target plugin_id, payload пуст) + тесты. DmState.accept/decline
  отправляет ответный control через тот же `dmPluginInviteSender`/pairwise DM.
  ChatState принимает ACCEPT/DECLINE только после расшифровки и передаёт
  `pluginInviteControlHandler` в DmState.resolvePluginInviteControl; тот
  проверяет, что это host-сессия, plugin_id совпадает, peer_id есть среди
  invited, затем accept/decline в своём store. Control не добавляется в
  пользовательскую DM-ленту; ACK отправляется только после валидной обработки.
  Ответ при ошибке отправки пока не персистится/не повторяется.
- `PluginInviteDirectory.eligible(...)` (Android plugin package) — будущий
  host-picker фильтр. Принимает только реальные снимки: активные groupContacts
  (groupId→DM-адрес+label), restrictedGroups (санкция Алисы), dmPeers
  (реальные DM-истории), personallyBlocked. Через core pluginInviteBases
  возвращает только адреса с хотя бы одним основанием; личный DM-бан
  исключает; сортирует и дедуплицирует; игнорирует self. Плагин не получает
  список. Сбор снимков из MainActivity и сам picker UI ещё не подключены.
- Уточнение пользователя: Roy НЕ проверяет безопасность/благонадёжность
  плагинов и не одобряет разработчиков; сторонний плагин пользователь
  запускает на свой страх и риск после предупреждения. Контракт §2/§3 и
  аудит исправлены: signature-permission отменён; токен выдаётся
  установленному пользователем плагину после явного запуска, а проверка
  UID/пакета/сертификата — техническая аутентификация вызывающего, не
  оценка поведения. TOFU/пиннинг — только целостность/непрерывность ключа.
  AIDL-служба ещё не реализована.
- Пользователь утвердил вариант 1 с поправками: без signature permission и
  без проверки добросовестности; запуск стороннего кода — осознанное решение
  пользователя после предупреждения. Начата техническая аутентификация:
  `PluginBindingAuth` (Android, чистая Kotlin) хранит одноразовые
  launch-токены (SecureRandom 32 байта, TTL 30с) и активные Binder-сессии
  (30мин). authenticateLaunch сверяет токен, UID, packageName и фактический
  сертификат вызывающего; любое предъявление расходует токен (повтор/чужой
  UID/не тот сертификат отклоняются). authorize проверяет то же на каждом
  вызове; revoke/revokeUid. Добавлены JUnit-тесты на одноразовость, TTL,
  несовпадение UID/сертификата, отзыв. Это ядро для AIDL-брокера; сама
  служба, выдача launch-токена UI и PackageManager-resolver ещё не подключены.
- Реализован `PluginPackageResolver` (Android): UID → единственный пакет →
  фактический signing cert SHA-256; multiple signers/shared UID/failure =
  отказ. `pluginCertificateSha256` покрыт JUnit.
- AIDL v1 handshake: `IPluginHostService.connect(pluginId,launchToken)` и
  `ICapabilityBroker.ping/getHostApiVersion/getPluginId/disconnect`.
  `PluginHostService` exported=true без signature-permission, action
  `com.hive.messenger.plugin.ACTION_HOST`; connect проверяет токен и
  UID/пакет/сертификат, возвращает Binder только после успеха, каждый вызов
  снова authorize. `PluginHostRuntime` — процессные auth/resolver, токен
  существует в памяти и теряется при смерти процесса. Реальных
  send/sendDm/getHistory/requestInvitePicker/sendPlugin в AIDL ещё нет.
  SDK Gradle `aidl=true`.
- Уточнение пользователя: плагины с той же подписью, что Roy, —
  собственные/системные, предупреждение о риске и TOFU для них не нужны.
  `pluginRequiresRiskWarning(hostCert,actualCert)` (case-insensitive hex)
  закрепляет это; registry уже даёт HostOwned. `PluginHostRuntime.issueLaunchToken`
  для стороннего сертификата требует thirdPartyWarningAccepted=true, для
  HostOwned — нет. Тест добавлен. Android CI последнего коммита ожидается.
- `PluginBindingAuth`: выдача нового launch-токена для pluginId отзывает все
  прежние pending-токены и сессии этого pluginId; `revokePlugin(pluginId)` для
  смерти/остановки процесса. Добавлен JUnit-тест нового запуска. Это снижает
  окно жизни осиротевшего Binder до явного нового launch/revoke.
- Полный CI `52611925980` на `a873554` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug и signed release.
  Это подтверждает компиляцию AIDL (`aidl=true`), PluginHostService,
  PluginPackageResolver, PluginBindingAuth/JUnit и new no-warning policy for
  host-signed plugins. Изменение отзыва при новом запуске (`b43bf3b`) —
  следующий короткий CI-прогон.
- Добавлена модель grants: `PluginCapabilityPolicy` (чистая Kotlin) —
  effective = declared ∩ userGranted ∩ HOST_SUPPORTED; allowlist не содержит
  sendVote/Join/membership/DAG; sendPlugin/onPluginMessage независимы от
  send/sendDm. `PluginGrantStore` (SharedPreferences plugin_user_grants_v1)
  хранит пользовательские grant'ы по pluginId+сертификату; смена cert
  сбрасывает, неизвестные caps санитизируются, новые caps не появляются
  автоматически. JUnit: пересечение, нет грантов по умолчанию, опасные caps
  отклоняются. Store ещё не подключён к AIDL/UI выдачи разрешений.
- AIDL `ICapabilityBroker.getGrants()` добавлен. PluginHostService в connect
  после токена/UID/сертификата дополнительно требует запись PluginRegistry
  с тем же сертификатом; разбирает сохранённый manifest и отдаёт только
  declared engine ∩ HOST_SUPPORTED ∩ явные пользовательские grants. Нет
  записи/несовпадение cert → connect null. getGrants перечитывает grants при
  каждом вызове (отзыв действует сразу), неавторизованный вызов →
  SecurityException. Это единственный capability-метод, реально добавленный
  в AIDL; send/sendDm/getHistory/requestInvitePicker/sendPlugin ещё нет.
- DmState.createGameInviteForPeer(peerDm, pluginId, gameId): host-метод
  создаёт приватную сессию в PluginSessionStore (host=selfDmAddress, invited
  ровно один выбранный peer), затем шлёт DM-приглашение тем же кодом.
  createPluginInviteDm проверяет существующую сессию, совпадение host/plugin/
  gameId и что peer в invitedPeers — без этого invite не отправляется.
  Если отправка не поставлена в очередь, сессия закрывается. Это связка
  sessions↔DM; UI host-picker, вызывающий метод после PluginInviteDirectory,
  ещё не реализован.
- PluginInviteHostResolver собирает host-снимок для picker из реальных
  GroupVault.listGroupIds/MembershipLog.state.members (только группы, где
  локальный self group peer активен), ModerationLedger bannedUntil/mutedUntil,
  IdentityStore.getGroupPeerPublicKeys→dmAddress, DirectMessageStore.listPeers
  и личных blockedPeers. Затем PluginInviteDirectory.eligible. Ошибки
  отдельных записей пропускаются (fail-closed, не расширяют список).
  MainActivity wiring и UI picker пока не подключены.
- Полный CI `52623646275` на `cb7fab9` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug и signed release.
  Подтверждены компиляция PluginInviteHostResolver, PluginGrantStore/AIDL
  getGrants, createGameInviteForPeer и исправленные тесты отзыва сессий.
- Начата передача plugin↔plugin Data: core `encode_plugin_data(session_id,
  plugin_id, application_type, payload)` + тест roundtrip/empty payload.
  Android PluginInviteDm.encodeData оборачивает magic/DM конверт. DmState
  sendPluginSessionData(sessionId,pluginId,applicationType,payload) проверяет
  открытую сессию, pluginId, canSend(self) и рассылает отдельный encrypted DM
  Data только deliveryRecipients (accepted, без host self). Возвращает true
  только если все удалённые постановки в outbox успешны. Входящая доставка
  Data в процесс плагина/local host callback и AIDL sendPlugin ещё не
  подключены; входящие Data пока отбрасываются. Личный DM-бан действует
  через ChatState.sendPluginPeerDm. Изменения ожидают CI.
- Двусторонний Data через callback: AIDL IPluginService.onPluginMessage
  (sessionId,fromPeerId,applicationType,payload); IPluginHostService.connect
  принимает callback. PluginHostRuntime регистрирует одно соединение на
  pluginId, linkToDeath отзывает сессию, старый callback снимается; доставка
  проверяет живой effective grant onPluginMessage. ICapabilityBroker.
  sendPlugin(sessionId,applicationType,payload) требует authorize и живой
  grant sendPlugin, вызывает MainActivity handler → DmState.
  sendPluginSessionData. Она рассылает Data удалённым accepted через DM и
  доставляет локальную копию callback Алисе; true только если все удалённые
  в очереди и локальная доставка принята. Входящий Data в ChatState
  расшифрован, декодирован из base64 и через pluginDataHandler → DmState
  проверяет открытую сессию, pluginId, accepted self/отправителя, затем
  доставляет плагину; ACK только после true. Пользовательскую DM-ленту Data
  не попадает. Изменения ожидают CI; возможны ошибки сгенерированных
  nullable типов AIDL/колбэков.
- Полный CI `52628310168` на `ca025b6` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug и signed release.
  Подтверждены генерация/компиляция callback AIDL IPluginService, connect с
  callback, AIDL sendPlugin с grant-проверкой, PluginHostRuntime connections,
  входящая/локальная доставка Data и интеграция ChatState/DmState/MainActivity.
  Сообщения проверены unit/CI, не device; реального установленного plugin APK
  для end-to-end запуска ещё нет.
- Core `PluginMessageStore` — отдельный персистентный журнал plugin↔plugin
  Data (SQLite). append_message(message_id,session_id,sender_peer_id,plugin_id,
  application_type,payload,created_at_ms) с валидацией/лимитом payload 1MiB и
  INSERT OR IGNORE (дедупликация message_id). history(session_id,plugin_id,
  limit≤1000) возвращает старые сначала, ограничение берёт последние N.
  Тест: дедупликация, scoping по session/plugin, порядок. Хост обязан до
  истории проверить участие в сессии. DmState/Main и AIDL getHistory ещё не
  подключены к этому store; входящие/исходящие Data пока не записываются.
- Журнал подключён: MainActivity открывает roy_plugin_messages.db и передаёт
  PluginMessageStore в DmState. sendPluginSessionData после всех удалённых
  постановок + локального callback пишет исходящую запись (общий journal id);
  входящий handler получает DM message id, после успешного callback пишет
  входящую запись (дедупликация по id). AIDL getHistory(sessionId,limit)
  требует authorize и живой grant getHistory; host handler DmState проверяет
  открытую сессию, pluginId и accepted self, затем возвращает JSON массив
  {messageId,sessionId,fromPeerId,applicationType,payloadBase64,createdAtMs}.
  Лимит ≤1000. Исходящая запись best-effort при ошибке журнала после
  доставки; входящая запись при ошибке возвращает false (без ACK, возможен
  повторный callback). Изменения ожидают CI.
- Полный CI `52633401583` на `00cdf5b` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug/release.
  Подтверждены PluginMessageStore, запись исходящих/входящих Data, AIDL
  getHistory с grant/участием, pluginDataHandler с messageId и wiring
  MainActivity. Device/e2e с реальным APK ещё не проверялись; UI и остальные
  capability-методы отсутствуют.
- AIDL `sendDm(peerId,payload)` добавлен: требует authorize и живой grant
  sendDm; Main handler → DmState.sendPluginVisibleDm. Он проверяет личный
  DM-бан и пустой payload, сохраняет видимое DM в DirectMessageStore с
  уникальным id, затем ChatState.sendVisibleDm шифрует pair-ключом/outbox с
  тем же id; при ошибке статус FAILED. Групповые санкции к DM не
  применяются. Это отдельно от скрытых PluginPeer::Data; grant sendDm не
  даёт sendPlugin. Пока не реализованы AUX send в группу и
  requestInvitePicker/UI. Изменения ожидают CI.
- PluginRegistry record дополнен packageName/appUid (JSON читает старые записи
  безопасными default ""/-1). Новый PluginLaunchCoordinator.prepareLaunch(
  pluginId, thirdPartyWarningAccepted): находит запись, PackageManager
  getApplicationInfo → фактический UID→PluginPackageResolver, требует
  совпадения packageName/cert/UID с реестром, определяет host-signed через
  pluginRequiresRiskWarning, для стороннего без согласия возвращает null;
  затем PluginHostRuntime.issueLaunchToken. Возвращает PreparedPluginLaunch с
  токеном. Это host-подготовка; доставить токен в запускаемый process плагина
  и UI предупреждения/списка игр ещё предстоит.
- Полный CI `52637036919` на `2d2ed71` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug/release.
  Подтверждены AIDL sendDm с grant и видимым DM, PackageManager привязка
  установленного плагина, launch-координатор с предупреждением только
  сторонним (собственные плагины Roy без предупреждения). Цель этапа 8
  «начать реализацию» достигнута; НЕ заявляется полный plugin-хост/UI/device
  приёмка. Остаются host UI установки/списка игр/предупреждений/grants/picker,
  реальный тестовый APK, AIDL send в группу/requestInvitePicker, e2e и Mesh
  device-тестирование; SD-5 — отдельный отложенный долг.
- Начата новая цель: первый plugin-APK — D&D помощник для удалённой игры.
  Архитектура/продуктовая рамка в docs/DND_ASSISTANT_PLUGIN.md: карточка
  персонажа, кубики, карта, справочник, аватары, голос, ИИ-GM как отдельные
  модули; минимальный APK для связи с хостом + локальная карточка/кубики.
  Реализация APK ещё не создана. Открыты решения пользователя: редакция и
  источник правил/лицензия, первый AI-провайдер и согласие на внешние
  запросы, путь голосовых capability; по умолчанию ничего из этого не
  выбирается молча.
- Пользователь выбрал: SRD 5.2 (D&D 2024), OpenAI-compatible endpoint с
  пользовательскими Base URL/моделью/ключом, стандартный массив
  15,14,13,12,10,8 с рекомендациями по классу. Голос требует подробного
  обсуждения: целевой вариант — host-owned запись/проигрывание с тем же UI
  Roy через новые plugin voice capabilities; детали в DND_ASSISTANT_PLUGIN.md
  §8. Код APK ещё не создан.
- Создан отдельный Gradle application module `:dnd-assistant`
  (plugins/dnd_assistant, applicationId com.hive.plugins.dnd, minSdk26,
  без MAIN/LAUNCHER). Manifest assets/plugin.json объявляет API1,
  sendPlugin/onPluginMessage/getHistory и будущие message_types dnd.*.
  signing_cert_sha256 пока placeholder 64 нулей: для реальной регистрации
  хостом нужен build-time fingerprint фактического ключа; сейчас APK
  собирается для автономной проверки UI/домена.
- Минимальный Kotlin-домен: CharacterSheet + CharacterGenerator (стандартный
  массив по классу, модификаторы, level/hp/tempHp с границами), DiceRoller
  всех DieType D2/D3/D4/D6/D8/D10/D12/D20/D100 с SecureRandom по умолчанию,
  count/modifier/dropLowest. Compose MainActivity: вкладки Персонаж/Кубики,
  генерация, name/level/HP/temp+/−, характеристики +/−, выбор кубика,
  анимация вращения и результат. RU/EN строки.
- JUnit CharacterSheetTest/DiceRollerTest добавлены. CI android job теперь
  загружает roy-dnd-debug-apk artifact. Код ещё не проверен CI; host_bridge
  AIDL-клиент, карта, справочник, аватары, голос, AI-GM пока не реализованы.
- Добавлен plugin host_bridge: копии AIDL IPluginHostService/ICapabilityBroker/
  IPluginService в module, `<queries><package com.hive.messenger>` и
  RoyHostClient. connect(token) биндит action com.hive.messenger.plugin.
  ACTION_HOST к пакету com.hive.messenger, передаёт callback, хранит broker
  только в памяти; токен из Intent extra launch_token не логируется/не
  пишется, очищается после connect. Методы ping/getGrants/getHistory/
  sendPlugin/disconnect. MainActivity подключает его при наличии extra и
  показывает статус Roy. Реальный launch flow хоста, который доставит token,
  ещё отсутствует; signing_cert placeholder не изменён. Код ожидает CI.
- Дизайн-правка по замечанию пользователя: карточка больше НЕ генерируется
  автоматически при открытии (старт — пустая ручная форма name="", hp0/max0,
  класс не выбран); CharacterGenerator вызывается только по кнопке
  «Сгенерировать». Добавлен ручной max HP +/−. Тёмная семантическая
  Material3-палитра deep slate + antique gold, safe drawing insets, кнопки
  ≥48dp, зазор 8dp. Использован skill ui-ux-pro-max/design_recommend/
  design_search: recommend ошибочно принял продукт за banking/GSAP web —
  финансовые советы отклонены, применены только общие a11y/touch правила и
  релевантная тёмная палитра. Требуется CI.
- Начата карта как независимый домен: MapToken(CHARACTER/MONSTER/MARKER,
  owner, normalized x/y, sizeCells, avatarAssetId), GridCalibration(origin/
  cell size/opacity — масштабируемая GM-решётка), MapState(imageAssetId,
  revision, grid, tokens), MapOperation SetGrid/UpsertToken/MoveToken/
  RemoveToken, MapActor(isGm). apply проверяет expectedRevision (stale
  rejected), координаты/размеры; решётку/метки/монстров меняет только GM,
  игрок — только своего CHARACTER. JUnit: GM grid, owner move, protection,
  stale, NaN. Это модель без UI/загрузки изображения/сетевой синхронизации.
- По требованию пользователя сверка кода с полной plugin-спекой и Qwen4
  аудит: docs/DND_ASSISTANT_PLUGIN.md §12. Главные развилки для решения:
  наш строгий паспорт с hostApiVersion/capabilities расширяет §17.4;
  DM-only plugin-session заменяет исходный group game_invite §9.4 (это
  более новое пользовательское требование); предупреждение
  «Запустить/Отменить» заменяет §18.4 экран доверенных разработчиков;
  SurfaceControlViewHost API30+ конфликтует с minSdk26. Контракт §3
  отстаёт от фактического AIDL v1 (нет части lifecycle/onInvite/send/
  requestInvitePicker/lastError).
- AI-GM: пользователь запретил дублировать агента в плагине. Архитектура
  изменена: плагин только приглашает существующего Roy-бота/агента как
  участника с peer_id по §9.9/§12.3/§13.2, без своего OpenAI-клиента,
  ключей и INTERNET. INTERNET permission из DND manifest удалён. В текущем
  репозитории исполняемый LLM/GameAgent не найден (есть только серено-тест
  game_move); реализации бота в Roy пока нет — отдельный долг хоста,
  плагин его не дублирует. Qwen-аудит также указал i18n hardcode и
  отсутствие release pipeline/mesh APK/static scan.
- По Qwen-аудиту исправлены доступные без новых решений пункты: MainActivity
  strings defaultClass/maxHp/status/diceResult/diceTotal вынесены в RU/EN;
  Android PluginCapabilityPolicy.HOST_SUPPORTED больше не объявляет мёртвые
  onMessage/onPeerState до реализации EventSink. Сам core parser всё ещё
  принимает эти engine-типы как разрешённые манифестом, но фактический
  effective grants хоста их исключает. Остальные противоречия (§17.4,
  group game_invite vs DM sessions, §18.4 warning, API30+ vs minSdk26,
  реализация Roy-бота) требуют решения/отдельного хостового среза и
  задокументированы в DND_ASSISTANT_PLUGIN §12.
- Уточнение пользователя по §18.4: противоречия нет — Roy не оценивает
  добросовестность, но пользователь может локально добавить developer_id +
  сертификат в доверенные; тогда предупреждение снимается, иначе остаётся.
  Добавлен TrustedDeveloperStore (SharedPreferences plugin_trusted_developers_v1,
  trust/revoke/isTrusted). pluginRequiresRiskWarning получил
  developerTrustedByUser=false; PluginLaunchCoordinator учитывает
  trustedDevelopers, но UI добавления в доверенные ещё нужно сделать.
  Смена cert не переносит доверие; новые capability всё равно требуют
  отдельного grant. Контракт §2 и DND docs исправлены.
- Полный CI `52743382678` на `6dea9a6` completed success: Rust core/relay,
  supply chain, Relay Docker, wreq JNI all ABI, Android debug/release.
  Подтверждён первый D&D plugin APK scaffold: Compose UI (ручная карточка,
  генерация только по кнопке, max HP/HP/tempHP/характеристики +/−, все
  DieType, анимация), AIDL host_bridge RoyHostClient, доменная модель карты,
  JUnit (CharacterSheet/DiceRoller/MapModel) и TrustedDeveloperStore/launch
  policy. Debug artifact: roy-dnd-debug-apk. ВАЖНО: signing_cert_sha256 в
  APK всё ещё placeholder; host UI выдачи токена отсутствует; реального
  plugin↔host Binder сеанса, device-проверки и остальных D&D функций (map UI,
  SRD, avatars, voice, AI bot bridge, install/private dir) ещё нет.
- Динамический паспорт D&D: assets/plugin.json теперь генерируется Gradle-
  задачей generateDndDebugManifest/releaseManifest из plugin.json.template и
  фактического SHA-256 signing certificate (java.security.KeyStore →
  X509Certificate). Debug подписывается debug-ключом, release — общим
  royRelease, если android/keystore.properties восстановлен из secrets;
  unsigned release теперь падает с явной ошибкой, а не пакует placeholder.
  Debug считается сторонним (debug cert) и требует предупреждения/локального
  доверия; release с тем же ключом Roy — собственный/системный. Старый
  статический assets/plugin.json удалён. Нужен следующий CI.
- Полный CI `52758919651` на `a2f750f` completed success: Rust/relay/
  supply chain/Docker/wreq, Android debug и signed release. Динамический
  паспорт подтверждён для обеих сборок. Скачан артефакт roy-dnd-debug-apk:
  внутри assets/plugin.json signing_cert_sha256 = d78193fdeebde66f49256c0060558e97ee933c9403b457f877a7aac84edf19b2
  (64 hex, не placeholder). Release использует royRelease из CI secrets и
  классифицируется как собственный/Roy-signed. Добавлен артефакт
  roy-dnd-release-apk (workflow upload); статический placeholder удалён.
  APK не устанавливался/не проверялся на устройстве; host UI выдачи launch
  token и реальный Binder session всё ещё отсутствуют.
- Начата host UI «Игры»: SettingsScreen получил кнопку (RU/EN games_title),
  MainActivity открывает PluginGamesDialog. Диалог читает PluginRegistry и
  TrustedDeveloperStore/PluginLaunchCoordinator, показывает записи, запускает
  D&D Activity с одноразовым launch_token через Intent extra; для
  недоверенного сертификата показывает предупреждение, при согласии снова
  готовит токен. Кнопка «Найти установленный D&D Assistant» читает
  PackageManager info и assets/plugin.json установленного
  com.hive.plugins.dnd, регистрирует через VerifyAndRegister (TOFU
  confirmedFirstUse=true как явное действие тестового импорта). Host manifest
  queries com.hive.plugins.dnd. Это минимальный тестовый UI; большинство его
  строк пока hardcoded RU (нужна локализация), полноценного установщика/
  списка grants/trust UI ещё нет. Код ожидает CI.
- Полный CI `52766808027` на `a3e3d41` completed success: все Rust/relay/
  supply-chain/wreq jobs, Android debug и signed release. Подтверждены
  PluginGamesDialog, null-safe PackageInfo.applicationInfo, импорт установленного
  D&D APK, warning/launch_token и сборка. `adb devices` на машине пуст:
  устройство/эмулятор не подключены, поэтому реальный сценарий установки Roy
  + D&D APK, открытия Настройки→Игры, регистрации, предупреждения, запуска и
  Binder `connected/ping` НЕ выполнялся. Это следующий обязательный шаг
  перед любыми заявлениями о device/e2e.
- Начат визуальный MapScreen в D&D APK (третья вкладка «Карта»): системный
  GetContent image picker, копия выбранного фото в app filesDir, BitmapFactory
  → ImageBitmap, Compose Canvas рисует изображение в квадратной области и
  GM-решётку с настраиваемыми размером клетки/opacity (Slider). GM Switch;
  кнопки добавляют локальные метки/героя/монстра в центр через MapOperation.
  Это начальный UI: нет перетаскивания/касания для размещения, нормального
  масштабирования/пан, avatar-картинок, персистентности карты, синхронизации
  ходов и i18n строк карты (hardcoded RU). Изменения ожидают CI.
- Полный CI `52779316647` на `d0d81c1` completed success: Rust/relay/supply
  chain/Docker/wreq, Android debug и signed release. Подтверждён MapScreen:
  GetContent picker/private copy/BitmapFactory/ImageBitmap, Canvas drawImage
  и grid-линии, Slider размера/прозрачности, GM Switch, добавление локальных
  меток/героя/монстра через applyMapOperation, MapModelTest. Визуальный UI
  компилируется/проходит unit, но НЕ проверялся на устройстве и остаётся
  неполным: нет перетаскивания/персистентности/синхронизации/локализации;
  Compose Canvas пока имеет аллокации Color/Offset внутри draw-лямбды —
  оптимизировать по §22.2.
- MapScreen cleanup: все строки вкладки/карты вынесены в RU/EN ресурсы
  (map_tab/load_photo/not_loaded/enable_grid/cell_size/opacity/marker/hero/
  monster/token_footer); цвета жетонов и радиус 10dp вынесены из draw-
  лямбды (top-level Color constants/remembered px). Сетка рисует MapGold с
  alpha параметром без .copy внутри draw. Остаются Offset-аллокации в
  циклах draw — следующий perf-долг. Изменения ожидают CI.
- Map zoom: локальный коммит 620d85b (ожидает пуша после CI e5a1b8a).
  Pinch detectTransformGestures + кнопки −/+/reset, zoom 1..6x, pan
  ограничивается (zoom−1)*size/2. graphicsLayer(scaleX/Y,translationX/Y)
  применён к единому Canvas, содержащему фото, GM-решётку и токены: они
  используют одну систему координат и масштабируются/сдвигаются синхронно.
- Полный CI `52791809804` на `88900d3` completed success: Rust/relay/supply
  chain/Docker/wreq, Android debug и signed release. Map pinch/pan/zoom
  controls компилируются и JUnit проходит. Zoom 1..6x и pan ограничен;
  graphicsLayer применяется к одному Canvas с фото+решёткой+токенами, значит
  сетка масштабируется вместе с картой. На устройстве жесты/карта ещё не
  проверялись (adb devices пуст).
- Map persistence/moves: добавлен MapLocalStore (filesDir/dnd_map_state.json
  version1: imageAssetId,revision,grid,tokens). MapScreen загружает состояние
  и Bitmap при старте, сохраняет через LaunchedEffect(state). Для каждого
  доступного токена показываются кнопки ↑↓←→ с шагом 0.025 нормализованной
  координаты через MoveToken и MapActor(local,gmMode); вне GM двигается
  только локальный CHARACTER. nextToken продолжает нумерацию после reload.
  Это шаговые локальные ходы, не drag; синхронизации с другими участниками
  всё ещё нет. Ожидает CI.
- Полный CI `52796090580` на `51853d0` completed success: все jobs, Android
  debug/release. MapLocalStore/load/save и arrow-step MoveToken подтверждены
  сборкой/JUnit. Это локальные ходы/персистентность только на одном
  устройстве; сетевой синхронизации карты нет. Устройство не подключено.
- Map avatars: для GM у каждого токена кнопка «Выбрать аватар» (RU/EN
  map_avatar_photo) открывает GetContent image/*, копирует в filesDir как
  dnd_avatar_<time>.img и через MapOperation.UpsertToken устанавливает
  MapToken.avatarAssetId. MapScreen декодирует avatarBitmaps (remember по
  tokens) и рисует ImageBitmap на Canvas вместо цветного кружка; при
  отсутствии файла остаётся цветной кружок. avatarAssetId уже сохраняется
  MapLocalStore. Менять аватар через UI пока может только GM. Аватар
  персонажа в самой карточке/личный аватар вне карты ещё не реализован.
  Ожидает CI.
- Полный CI `52799843883` на `651b474` completed success: Rust/relay/supply
  chain/Docker/wreq, Android debug/release. Аватары токенов карты подтверждены
  сборкой/JUnit. Далее добавлен локальный CharacterScreen avatar: GetContent
  image/* копирует filesDir/dnd_character_avatar.img, ImageBitmap
  декодируется и показывается 96dp, повторно загружается при открытии экрана.
  Кнопка RU/EN character_avatar_choose. Это локальный аватар карточки; ещё
  нет камеры напрямую, UI аватаров монстров вне карты и синхронизации. Ждёт CI.
- Полный CI `52803866260` на `68146bb` completed success: Rust/relay/supply
  chain/Docker/wreq, Android debug/release. Подтверждён CharacterScreen
  avatar picker/сохранение/показ, а также удаление статического
  placeholder assets/plugin.json из git. Устройство не подключено, e2e не
  выполнялся.
- Начат SRD 5.2 справочник: доменная модель CompendiumEntry(id,title,category,
  text,source,license) и CompendiumSearch (мульти-слово, title/category/body
  ranking, предел); JUnit CompendiumSearchTest. Добавлен assets/
  srd_5_2_starter.json с CC-BY attribution и только 6 стартовыми выдержками
  (d20 tests, advantage, proficiency bonus, ability modifiers, bonus actions,
  reactions) — это явно НЕ полный SRD. CompendiumScreen: загрузка JSON,
  поиск, вывод source/license, empty state; RU/EN UI. MainActivity добавляет
  вкладку «Правила» в горизонтально прокручиваемую строку вкладок. Тексты
  статей пока только английские; полного импорта SRD 5.2/русской локализации
  ещё нет. Ожидает CI.
- Полный CI `52807882493` на `2f4ba9f` completed success: Rust/relay/supply
  chain/Docker/wreq, Android debug/release. CompendiumSearch/Test,
  CompendiumRepository/Screen, SRD starter JSON и вкладка Правила подтверждены
  сборкой/тестами. Это только 6 английских стартовых выдержек SRD 5.2 с
  атрибуцией; полного SRD/русской локализации текстов ещё нет. Устройство
  не подключено, e2e не выполнялся.
- CharacterLocalStore: приватный filesDir/dnd_character_sheet.json version1
  сохраняет name/className/level/шесть характеристик/hp/maxHp/tempHp.
  CharacterScreen при открытии восстанавливает сохранённую карточку; если
  файла нет — прежняя пустая ручная форма (автогенерации по умолчанию нет).
  LaunchedEffect(sheet) автосохраняет изменения; load валидирует/clamps
  диапазоны и hp≤maxHp. Изменения ожидают CI.
- CI `52811897385` на `4063599`: Android debug и signed release — success.
  CharacterLocalStore/load/autosave подтверждены сборкой/JUnit (Rust/relay/
  wreq уже были success до Android). Устройство всё ещё не подключено.
- Host Games dialog i18n cleanup: hardcoded RU строки заменены RU/EN
  ресурсами games_empty/registered_title/launch_plugin/find_dnd/records/
  close/third_party_title/risk_warning/launch/cancel/status. Пока коды
  статусов (launched/registered/error codes) выводятся как техническое
  значение после «Статус:». Логика не изменена. Ожидает CI.
- Голос: следующий крупный срез требует host-owned API/UI (запись/хранение/
  воспроизведение через существующие VoiceRecorder/плеер Roy), пока не
  реализовано; в плагине по-прежнему нет RECORD_AUDIO. Голосовое
  тестирование/реализация не заявляются.
- Plugin accepted-session discovery: core PluginSessionStore.sessions_for_peer
  returns only open sessions where peer state accepted (invited/declined/closed
  omitted), Rust test added. Android AIDL ICapabilityBroker.getPluginSessions()
  added; PluginHostService требует authorize and at least one grant
  sendPlugin/onPluginMessage/getHistory; returns IDs from DmState.
  DmState.pluginSessionIds filters sessionsForPeer(selfDmAddress) by pluginId;
  PluginHostRuntime sessionsHandler wired Main. AIDL copies synced in plugin;
  RoyHostClient.getPluginSessions. Это позволяет плагину после accept узнать
  свой sessionId; сетевой D&D UI/lobby ещё не подключён. Исправлен пропущенный
  import com.hive.messenger.R в PluginGamesScreen, который уронил CI
  52817042916; новый CI ожидается.

### Этап 7: capability gate и блокировка DM
- Ledger: UniFFI enum `ModerationCapability { Read, SendMessage, SendMedia,
  React, DirectMessage, PluginAction }` и `allows_capability(group,target,
  capability,now)`. Read разрешён всегда; остальные capability разрешены
  только при отсутствии активного мьюта/бана (делегирует can_send).
- Android `sendDm` проверяет isAllowedToSend() до шифрования/outbox — DM не
  отправляется при активном ограничении. sendReaction и очередь уже были
  закрыты ранее.
- Тест в restrictions: при мьюте Read=true, SendMessage/SendMedia/React/
  DirectMessage/PluginAction=false.
- Коммиты `2baf9cb`, `9beffe4`, `457e6f3`. CI `51970262857` completed
  success — Rust core/relay, supply chain, Relay Docker image, wreq JNI all
  ABI, Android debug и signed release. На устройстве не проверялось.
- В проекте отсутствует полноценный plugin host/рантайм: PluginAction
  представлен только авторитетным ledger API-gate, который будущий хост
  обязан вызывать. Это ограничение реализации, а не device-проверка.
- Аудит §25: DAG `Unmute` больше НЕ снимает активный мьют произвольным
  активным автором. Он принимается только после истечения until (идемпотентная
  очистка), иначе ledger возвращает ошибку; срок активного мьюта не может быть
  сокращён подписанным Unmute. Android `proposeModeration` также запрещает
  замьюченному/забаненному инициировать новые запросы. Коммит `6b8a225`,
  CI `51976597240` completed success — Rust core/relay, supply chain, Relay
  Docker image, wreq JNI all ABI, Android debug и signed release. Device
  acceptance по-прежнему не выполнялась.

### Этап 7: runtime-автозамена неявившегося судьи
- Ledger хранит `request_salt` (миграция), сохраняет его при обработке
  ModerationRequest. `replace_absent_judge(case_id,active_members,now_ms)` на
  первом deadline судейского дела до продления находит судью без записи в
  moderation_votes, выбирает следующего кандидата по salt, исключая истца,
  объект и текущих судей, обновляет тройку и выставляет extended=1.
- Android секундный тик вызывает replaceAbsentJudge до extendJudgeTimeout;
  ручной replace_judge API и тест сохранены.
- Коммиты `616ba2f`,`a6224e3`. CI `51979878181` полностью success (Rust
  core/relay, supply chain, Relay Docker image, wreq JNI all ABI, Android
  debug и signed release). Отдельный тест `3b5f1fc` добавлен после этого
  прогона, rustfmt исправлен `facda3a`, Rust core CI `51982712388` успешен.
  Device acceptance не выполнялась.

### Этап 7: автоматическая эмиссия Mute/Ban после passed
- Ledger: `ModerationPassedDecision {case_id,target,action,mechanism,
  until_ms,reason}` и таблица `moderation_decision_emitted`.
  `pending_passed_decisions(group,now)` возвращает passed-дела без emitted;
  для Mute срок считается через stacked_mute_until, для Remove — по числу
  предыдущих passed-удалений (текущее вычитается).
  `mark_decision_emitted(case_id,now)` фиксирует выдачу.
- Android `emitPendingModerationDecisions` создаёт подписанные
  Mute/Ban payload, appendDagEvent, apply_event, mark emitted, DAG sync;
  вызывается из секундного тика и после голосования.
- Тест `passed_decision_is_emitted_once_with_stacked_mute_duration`:
  4 одобрения → passed → pending Mute с until=now+1h → после mark список пуст.
- Коммиты: `0795db6`,`8d282c7`; CI `51972924744` полностью success
  (Rust core/relay, supply chain, Relay Docker, wreq JNI, Android debug и
  signed release). Тест `c0a9f57` добавлен после этого прогона; `rustfmt`
  исправлен `841205a`, Rust core этого коммита успешен. На устройстве не
  проверялось.
