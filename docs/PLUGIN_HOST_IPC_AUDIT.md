# Аудит plugin-хоста и черновик IPC-контракта (этап 8, §11.1 п.8)

> Уточнение от 29.12.2026: рекомендация ActivityView в этом аудите исправлена —
> `android.app.ActivityView` является скрытым/system/test API и не подходит
> обычному приложению. Актуальные решения и открытая развилка рендера — в
> [PLUGIN_HOST_IPC_CONTRACT.md](PLUGIN_HOST_IPC_CONTRACT.md).
>
> Второе уточнение от 29.12.2026: предложение `PLUGIN_BIND` с
> `signature|privileged` из этого черновика **отменено**. Оно противоречит
> §9.8/§17.5: сторонний разработчик с собственным ключом должен работать без
> подписи Roy. Актуальная модель — токен и проверка UID/пакета/сертификата
> без проверки поведения; Roy не одобряет плагины, а предупреждает
> пользователя. См. контракт §2/§3.

Дата: 2026-12-29. Документ — аудиторский/проектный; кода не содержит и ничего не меняет.
Источник истины: `docs/spec-v2.9.md` (§8, §9, §11, §12.2, §16, §17, §22, §23.18, §25.4).
Фактическое состояние: `docs/CURRENT_STATUS.md`, `core/src/moderation.rs`, `core/src/types.rs`, `core/src/wire.rs`, Android-клиент.

---

## 1. Вывод аудита: текущее состояние и пробелы

### 1.1 Что уже есть

| Артефакт | Где | Статус |
|---|---|---|
| Типы сообщений `PluginManifestRequest`, `PluginManifest`, `PluginMissing`, `GameInvite`, `GameState`, `GameMove`, `GameResult`, `GameResign` | `core/src/types.rs` (`MessageType`, строки 41–49), wire-коды 9/10 в `core/src/wire.rs` (173–174, 201–202) | Есть; payload-структуры для них не зафиксированы |
| Capability-gate модерации: `ModerationCapability { Read, SendMessage, SendMedia, React, DirectMessage, PluginAction }` и `ModerationLedger::allows_capability(group, target, capability, now)` | `core/src/moderation.rs` (262–270, 700–716) | Есть. `Read`/`DirectMessage` разрешены всегда; остальные — только без активного мьюта/бана в **этой** группе (делегирование `can_send`, строки 691–716) |
| Android-интеграция ledger: `isAllowedToSend()` → `canSend(chatId, selfPeerId, now)` с fail-closed (при ошибке — false) | `android/app/src/main/java/com/hive/messenger/ui/chat/ChatScreen.kt` (1054–1062), используется в `enqueue` и отправке медиа | Есть для групповых сообщений/медиа; `sendDm` намеренно проверяет только локальный личный бан, а не групповой ledger; для плагинов вызовов нет — хоста нет |
| Персистентный ModerationLedger (SQLite), DAG-события Mute/Ban, автоэмиссия после passed, автозамена судьи | `core/src/moderation.rs`; `docs/CURRENT_STATUS.md` (разделы «Этап 7», 278–577) | Есть, CI-зелёный, device-приёмка по модерации не выполнялась |
| Bulk-приоритет очереди и упоминание «APK плагинов» | `core/src/types.rs` (`Priority::Bulk`, строки 21–22), спека §5.1 | Есть в ядре очереди |
| Транспортный слой (BLE/WiFi Direct/WSS) как общий `Transport`-интерфейс | `android/.../transport/Transport.kt` | Есть, готов как канал доставки вложений |

### 1.2 Чего нет (пробелы этапа 8)

1. **Plugin-хоста/рантайма нет вообще.** `CURRENT_STATUS.md` («Этап 7: capability gate и блокировка DM», строки 535–537) прямо фиксирует: `PluginAction` — только авторитетный ledger API-gate, который будущий хост обязан вызывать. В Android-коде (`android/app/src/main/**`) нет ни одного упоминания plugin/Plugin — подтверждено grep'ом.
2. **Нет isolated process**: в `AndroidManifest.xml` единственная Activity — `MainActivity` (exported, launcher); нет ни service с `android:isolatedProcess="true"`, ни `android:process`, ни AIDL-каталога (`app/src/main/aidl` отсутствует).
3. **Нет загрузчика/реестра плагинов**: нет приватного хранилища APK, нет проверки подписи/TOFU, нет реестра установленных плагинов, нет списка «Игры» в UI.
4. **Нет capability-брокера**: единой точки, через которую плагины получали бы send/sendDM/game_invite и проходили проверку ledger, не существует; headless-API движка (§8: `send`, `onMessage`, `getHistory`, `sendDM`, `onPeerState`) в Kotlin-клиенте как плагин-видимый фасад не реализован.
5. **Нет обработки wire-типов 9/10** (`PluginManifestRequest`/`PluginManifest`): типы есть в enum, но ни один код не отправляет/не разбирает их (mesh-доставка плагина, §9.6, не реализована).
6. **Нет хост-API версии/minHostVersion**: поле `minHostVersion` из паспорта `plugin.json` (§17.4) не с чем сверять — в клиенте нет объявленной версии host API.
7. **Нет конвейера**: шаблона плагина, validate-contract, CI-проверок capability-манифеста (§16.6, §22.7) — этап 15, вне этапа 8, но контракт IPC обязан быть к нему готов.
8. **`sendDm` проверяет только блокировки DM-пары** (`isDmPeerBlocked`), а не ledger `DirectMessage` per-group — для плагин-хоста это осознанно не мешает (см. §2.1 ниже, решение пользователя), но брокер обязан проверять явно.

### 1.3 Ключевые проектные решения пользователя (зафиксированы в задаче, учитывать как авторитетные)

- Вызовы plugin capabilities должны проходить через ledger-проверку активного мьюта/бана группы.
- **Личные DM и действия в других группах групповым мьютом не блокируются** — это уже отражено в `allows_capability`: `Read` и `DirectMessage` всегда `true`; блокировка покрывает только `SendMessage`/`SendMedia`/`React`/`PluginAction` в контексте **конкретной** группы (`group_id` — параметр). Хост обязан вызывать gate с тем `group_id`, к которому относится действие.

---

## 2. Авторитетные ограничения из §9 и §23.18

1. **Изолированный процесс** (§9.1, §9.2, §23.18): плагин — отдельный APK в **приватной директории хоста**, исполняется в отдельном/isolated process; `DexClassLoader` внутри процесса хоста — устаревшая остаточная реализация этапа 1, **не целевая архитектура и не развивается** (§9.3). API плагинов проектируется под IPC с самого начала.
2. **IPC через capability-брокер** (§9.1, §23.18, §7 строка 352): обмен хост↔плагин только через Binder/AIDL-брокер; плагин не получает прямой доступ к сетевым API и хранилищам хоста (§9.8). Полный AIDL-контракт спека намеренно не фиксирует — «проектируется на этапе 19» (§9.5); этап 8 фиксирует черновик (раздел 3 этого документа) и не противоречит спеке.
3. **Launcher Activity отсутствует** (§9.2): плагин запускается только изнутри хоста; в манифесте плагина — без LAUNCHER-интент-фильтра (проверять при загрузке).
4. **Surface/ActivityView** (§9.5): плагин рендерит UI в **своём** процессе; хост показывает поток/поверхность через SurfaceView/TextureView или ActivityView; переключение чат↔игра — стандартная навигация, игра в фоне продолжает получать ходы через `onMessage`. Исторический `ComposePlugin.getPluginUI()` не переносим в isolated process (§9.2, §22.2).
5. **Capability-манифест** (§9.1, §23.18, §9.8): плагин объявляет нужные разрешения (камера, уведомления, типы сообщений); хост выдаёт только разрешённое; плагин не запрашивает собственные опасные разрешения — всё делегируется хостом.
6. **Запрет membership-событий и ключей** (§9.1, §9.3, §23.10, §23.18): плагинам запрещено отправлять membership-события; плагины не видят ключи — доступ к ним только через capability-брокер. Служебные сообщения: schema version, подпись, идемпотентность (§23.18).
7. **Подпись и происхождение APK** (§9.3, §9.8, §17.4–17.5): проверка подписи до загрузки/установки; подпись стороннего разработчика допускается, централизованная подпись «Роя» не требуется; `signing_cert_sha256` из паспорта `plugin.json` сверяется с фактическим сертификатом; доверие — TOFU + пиннинг + экран «Доверенные разработчики» (§17.5, §18.4), диалог установки — единственное действие пользователя (§23.18: «Доверять и установить / Установить без доверия / Отмена»).
8. **Версии host API** (§9.2, §9.8): плагин компилируется против версии host-API из `minHostVersion`; при несовместимости хост отклоняет загрузку и показывает сообщение.
9. **Запрет membership-событий + headless-API** (§9.7): всё взаимодействие плагина с движком — через headless-API (§8): send/onMessage/getHistory/sendDM/onPeerState; payload JSON или бинарный с полем `type`; `sequence_number`/`turn_id` рекомендованы; порядок доставки не гарантирован; игровые сообщения — приоритет high, без вытеснения текста/голоса (§9.5).
10. **Модерация на брокере** (§25.4): замьюченному запрещено «любые действия в плагинах, порождающие сообщения другим участникам (хост блокирует send/sendDM/game_invite/vote на уровне capability-брокера)»; «мьют — флаг в состоянии участника; проверка на уровне capability-брокера; плагин не может обойти, так как не имеет прямого доступа к транспорту». При этом (§25.4, «Разрешено»): замьюченный может читать, присутствовать, входить в плагины без взаимодействия (локальная игра с ботом), смотреть чужие игры. **Скоупинг per-group по решению пользователя**: групповой мьют блокирует действия только в своей группе; DM и другие группы не затрагиваются (совпадает с `allows_capability`).
11. **Mesh-доставка плагина** (§9.6, §17.6): `plugin_manifest_request` → ответ `plugin_manifest` или `plugin_missing` → APK как обычное вложение (Wi-Fi Direct → BLE/gateway, bulk-очередь, не вытесняя текст/голос) → приёмник сохраняет в приватную директорию → диалог «Установить?» → системный установщик (`ACTION_VIEW` + `application/vnd.android.package-archive` или PackageInstaller). Молчаливая установка невозможна — всегда явное подтверждение пользователя. Вместе с APK передаётся `plugin.json`.
12. **Стек плагина** (§22.2–22.4, §9.1): базово Kotlin + Compose Canvas без `.so`; libGDX — только для аркад, один ABI; AndEngine/Python-runtime/Rust-переписывание — запрещены. Хост-контракт не должен ничего предпосылать о движке рендера, кроме «плагин рисует сам, хост показывает».

---

## 3. Черновик контракта IPC (проект этапа 8; требует утверждения пользователем)

Принцип: хост — процесс `com.hive.messenger`; плагин — отдельный APK со своим процессом (см. §4 «установка обновлений» — процесс плагина и есть APK-процесс; «isolated process» в смысле спеки = отдельный процесс чужого APK, не `:isolated`-песочница Android, см. открытый вопрос OQ-4). Brokers живут в хост-процессе. Направление вызовов: плагин → хост (capabilities), хост → плагин (жизненный цикл, рендер-события, входящие сообщения).

### 3.1 Компоненты и именование

| Компонент | Процесс | Назначение |
|---|---|---|
| `PluginHostService` (AIDL service, `android:process=":plugin_host"` — опционально, см. OQ-4) | хост | Точка binds'а плагина; выдаёт capability-токены |
| `CapabilityBroker` (внутренний Kotlin-объект, не AIDL) | хост | Единственный владелец capability-реализаций; проксирует вызовы плагина через проверку ledger |
| `PluginRegistry` | хост | Реестр установленных APK: plugin_id, version, хеши сертификата, TOFU-записи, пути приватной директории |
| `PluginInstaller` | хост | Загрузка APK из приватной директории/GitHub/mesh, проверка подписи, `signing_cert_sha256`, minHostVersion, минт-запуск системного установщика (§9.6) |
| `PluginService` (AIDL, реализуется плагином) | плагин | Контракт, который обязан реализовать каждый плагин |
| `PluginEventSink` (AIDL callback, реализуется хостом) | хост | Callback для входящих сообщений и peer-state плагина |
| `GamesListScreen` / `GameHostScreen` | хост | Список «Игры» (§9.4) и контейнер рендера (§9.5) |

Интенты/экшены (только internal, всё `exported=false` кроме bind-сервиса, который защищается capability-токеном и signature-permission):
- `com.hive.messenger.action.BIND_PLUGIN_SERVICE` — плагин привязывается к `PluginHostService`;
- `com.hive.messenger.action.PLUGIN_INSTALLED` / `PLUGIN_UPDATED` / `PLUGIN_REMOVED` — широковещательные обновления списка «Игры» (internal, `exported=false`, receiver в MainActivity);
- Установка APK через mesh — системный интент (§9.6): `ACTION_VIEW` + `application/vnd.android.package-archive` или PackageInstaller.

Правозащита бинда: `PluginHostService` объявляется с `android:permission="com.hive.messenger.permission.PLUGIN_BIND"` (signature-level, `protectionLevel="signature|privileged"`); плагин дополнительно предъявляет одноразовый `capability_token`, выданный `PluginInstaller` при проверенной установке (см. §3.4).

### 3.2 AIDL-интерфейсы (минимальный набор)

**`IPluginService.aidl`** — реализуется плагином, хост получает через bind + `linkToDeath`:

```aidl
interface IPluginService {
    // Lifecycle (хост → плагин)
    PluginInfo getPluginInfo();          // plugin_id, version, hostApiVersion, capabilities[]
    void onCreate(in Bundle hostContext); // broker endpoint + capability_token
    void onResume();                     // игра на экране
    void onPause();                      // свёрнута; continues onMessage (§9.5)
    void onDestroy();

    // Render (хост → плагин)
    void onSurfaceChanged(int width, int height, int format); // размеры/поворот
    // поток кадров: плагин рендерит сам, хост показывает (см. 3.3)

    // Engine events (хост → плагин, через PluginEventSink-подписку)
    void onGameMessage(String groupId, String peerId, String type, in byte[] payload); // фильтрованные по type
}
```

**`ICapabilityBroker.aidl`** — хост-эндпоинт, вызывается плагином (brain: все «делающие» вызовы):

```aidl
interface ICapabilityBroker {
    // §8 headless-API, только разрешённые манифестом:
    boolean send(String groupId, String type, in byte[] payload);      // приоритет: игровые → high
    boolean sendDm(String peerId, String type, in byte[] payload);     // проверка DirectMessage-гейта
    byte[] getHistory(String groupId, int limit);
    boolean sendGameInvite(String groupId, String pluginId, String version, String role); // game_invite (§8.1)
    boolean sendVote(String groupId, in byte[] payload);               // moderation vote (§25), gate проверяется

    // Capability-манифест и запрос разрешений:
    CapabilityGrant[] getGrants();                  // что выдано этому плагину
    boolean requestRuntimePermission(String permission); // напр. камера — через хост (§9.8)

    // Отказ/ошибка:
    BrokerResult lastError();                        // reason-code (см. 3.5)
}
```

**`PluginEventSink.aidl`** — реализуется хостом, передаётся плагину в `onCreate`: `void onMessage(String groupId, String peerId, String type, in byte[] payload); void onPeerState(String peerId, boolean online);`

Минимальный жизненный цикл рендера (§9.5, конкретный мост проектируется на этапе 19 — фиксируется только принцип): хост показывает ActivityView/ SurfaceView-контейнер; плагин рендерит в свой Surface. Для первого вертикального среза (этап 8) достаточно варианта `SurfaceView` + `SurfaceHolder.Callback` с обменом `SurfaceControl` через `SurfacePackage`/`SurfaceControlViewHost` (механизм Android для cross-process Surface) — точный выбор Surface-моста остаётся за этапом 19, контракт `IPluginService` выше не зависит от него.

### 3.3 Capability-вызовы и поток данных

- **Только** вызовы через `ICapabilityBroker` (нет прямого транспорта, нет ключей, нет membership — §9.1/§9.7/§23.10). Хост-реализация `send(...)` инкапсулирует: подстановку schema version и подписи служебных сообщений (§23.18), шифрование (групповой ключ / ECDH-ключ DM), постановку в outbox, приоритеты (§4.2: игровые — high; APK — bulk).
- Плагин **не** получает ключи, не видит `Transport`, не видит outbox/Storage — только JSON/`byte[]` payload с полем `type`.
- `onGameMessage` хост-фильтр по `type` (`game_move`, `game_state`, …) — плагин подписан на свои типы (§8 `onMessage`).

### 3.4 Capability-манифест (формат)

Паспорт публикации — `plugin.json` (§17.4): `plugin_id, name, version, minHostVersion, developer_id, repo_url, signing_cert_sha256, changelog`.
Capability-манифест — часть того же паспорта (или отдельный `capabilities`-блок; предложение: внутри `plugin.json`):

```json
{
  "plugin_id": "com.example.chess",
  "version": "1.0.0",
  "minHostVersion": "2.9.0",
  "hostApiVersion": 1,
  "signing_cert_sha256": "...",
  "capabilities": {
    "engine": ["send", "sendDm", "getHistory", "sendGameInvite", "onMessage"],
    "message_types": ["game_state", "game_move", "game_result", "game_resign"],
    "runtime_permissions": [],
    "notifications": false,
    "camera": false
  }
}
```

Хост выдаёт grant только на пересечении: объявленное в манифесте ∩ разрешённое §9.8/§23.18 ∩ решение пользователя при установке (диалог §18.4). `hostApiVersion` — целое; `minHostVersion` — semver строка (§17.4); при несовместимости загрузка отклоняется с сообщением (§9.2).

### 3.5 Проверка прав с ModerationLedger

Каждый «делающий» вызов брокера выполняется так (fail-closed):

1. Хост извлекает `(group_id, self_peer_id)` из контекста вызова — **контекст хоста, не плагина** (плагин не передаёт свой peer_id в gate; gate вызывается от имени пользователя-владельца хоста).
2. Для `send`/`sendGameInvite`/`sendVote` в группе G: `moderationLedger.allows_capability(G, self, ModerationCapability::PluginAction, now)` — если false (активный мьют/бан в G), вызов отклоняется с `BROKER_MUTE_BLOCKED`, сообщение не шифруется и не попадает в очередь.
3. Для `sendDM(peer)`: по решению пользователя **не** блокируется групповым мьютом — проверка идёт по DM-механизму (`isDmPeerBlocked` / доступность ключа пары, как в `ChatScreen.sendDm`), а `allows_capability(..., DirectMessage, ...)` по спецификации ledger всегда `true`.
4. Для `Read`-подобных операций (getHistory, onMessage, вход в локальную игру) — разрешено всегда (§25.4 «Разрешено замьюченному»; `allows_capability(Read)` = true).
5. **Ошибка ledger (исключение БД) = отказ** (fail-closed), как уже сделано в `ChatScreen.isAllowedToSend()`.
6. Плагин не может подделать проверку: gate живёт в хост-процессе, плагин не имеет ни ledger-объекта, ни транспорта; повторная попытка «в обход» = прямой вызов невозможна (нет API).

Матрица (группа G, замьючен в G): `send(G)` — нет; `sendGameInvite(G)` — нет; `sendVote(G)` — нет; `sendDM` — да; `getHistory(G)` — да; вход в локальную игру — да; «смотреть чужие игры» — да (§25.4). В других группах H (не замьючен): всё как обычно.

### 3.6 Versioning / несовместимость

- `hostApiVersion` (int) — версия контракта IPC хоста; `minHostVersion` (semver) — минимальная версия хоста. Правила: хост отклоняет плагин при `hostApiVersion` плагина ∉ набору поддерживаемых хостом; при `minHostVersion` > версии хоста — отклонение с сообщением (§9.2/§9.8).
- Новые методы AIDL добавляются **только в конец** и с optional-семантикой; старые плагины продолжают работать (как wire-правило `MessageType` в `core/src/types.rs`).
- Служебные payload'ы: schema version поле + подпись + идемпотентность (§23.18).

---

## 4. Модель угроз и fail-closed проверки

| Угроза | Механизм защиты | Проверка |
|---|---|---|
| Недоверенный/подменённый APK | Проверка подписи до загрузки/установки (§9.3); сверка `signing_cert_sha256` из `plugin.json` с фактическим сертификатом (§17.4); TOFU + пинning: смена ключа при обновлении — блокирующий диалог, по умолчанию отказ (§17.5); «системный/собственный» плагин (ключ хоста) — без TOFU | Тест: APK с другим ключом при известном plugin_id → отказ; смена ключа → диалог |
| Кража capability-токена другим приложением | Signature-level permission на `PluginHostService`; одноразовый `capability_token`, перевыпускаемый при рестарте плагина; bind отклоняется без валидного токена; токен не передаётся в логах/диагностике | Интент-тест: стороннее приложение не может забиндиться |
| Обход moderation gate | Gate в хост-процессе; плагин не имеет доступа к ledger/транспорту/ключам; единственный путь — broker; ошибки ledger = отказ (fail-closed) | Юнит-тест broker: мьют в G → send/sendGameInvite/vote отклонены, DM/чтение разрешены; исключение ledger → отказ |
| Подмена send / sendDM / game_invite / vote | Payload подписывается/шифруется хостом (плагин не трогает ключи); membership-типы (`GroupKeyRotate`, `PublicKeyExchange`, `SenderKeyDistribution`, DAG) — вне whitelist'а брокера: отклоняются жёстко (запрет membership, §9.1/§23.18); vote — только как payload модерации через gate; game_invite проверяется на соответствие установленному plugin_id/version | Тест: попытка send("sender_key_distribution") → отклонено; invite с чужим plugin_id → отклонено |
| Surface/rendering-атаки | Рендер в процессе плагина, хост только показывает Surface (§9.5); хост-контейнер не отдаёт плагину хостовое UI/ввод; ActivityView-путь ограничивает переходы; при death плагина — контейнер закрывается с сообщением, без зависшего Surface | Тест: kill плагина во время партии → хост показывает «плагин упал», чат работает |
| Установка обновлений | Обновление — только через системный установщик с подтверждением пользователя (§9.6/§17.5); пинning ключа при обновлении; новый APK проверяется до перезапуска процесса; состояние партии хост сохраняет (игра восстанавливается из истории — §8 «replay») | Тест: обновление с другим ключом → диалог; обновление при активной партии → состояние сохранено |
| Переполнение/DoS через IPC | Лимиты payload'ов broker'а (лимиты очереди §5.1 как ceiling); таймауты на вызовы плагина; при death — `linkToDeath` → очистка токена | Фuzz/лимит-тесты на этапе 19 |
| Молчаливая установка | Отсутствует by design: Android требует явного подтверждения (§9.6, честное ограничение спеки) | UI-тест |

Общее правило fail-closed (AGENTS.md §0, CURRENT_STATUS «доступ не ослабляем»): любая неоднозначность (нет токена, ошибка ledger, несовместимая версия, не-белый тип) = отказ с явным сообщением пользователю, без тихого fallback.

---

## 5. Пошаговый план реализации этапа 8 (вертикальные срезы)

Порядок соблюдает §11.1 (плагины/игры — п.8) и критерии §12.2/§12.6. Каждый срез проверяем независимо.

**Срез 8.1 — Аудит и контракт (этот документ + утверждение).**
Критерий: пользователь утвердил IPC-контракт (раздел 3), capability-манифест и fail-closed матрицу. Код не меняется.

**Срез 8.2 — Хост-каркас: реестр и установка.**
`PluginRegistry` + `PluginInstaller`: приватная директория, проверка подписи/`signing_cert_sha256`, TOFU-запись, диалог §18.4, список «Игры» в UI (§9.4, навигация как в RoyNavigation). Критерии §12.2: «плагин устанавливается в приватную директорию и запускается из списка»; подпись проверяется до загрузки; несовместимая версия отклоняется.

**Срез 8.3 — Минимальный isolated plugin host + capability broker.**
`PluginHostService` + `CapabilityBroker` + AIDL-контракт 3.2; hostApiVersion-гейт; токенизация. Критерии: плагин без токена не биндится; broker-вызовы без grant'а отклоняются.

**Срез 8.4 — Тестовый плагин (эталонный «Hello-Game»).**
Минимальный APK-плагин (без launcher-активности): getPluginInfo → рендер простого поля через Surface-мост → send одного игрового типа. Критерии: запуск из «Игр», рендер в контейнере хоста, одно сообщение в ленту с приоритетом high.

**Срез 8.5 — Модерация в брокере.**
Интеграция `allows_capability(PluginAction)` по матрице 3.5; юнит-тесты: мьют/бан в G блокирует send/sendGameInvite/vote; DM и другие группы не блокируются; fail-closed при ошибке ledger. Критерий §25.4.

**Срез 8.6 — Игры/Game API.**
Полный headless-API (§8) в брокере: getHistory/onMessage/onPeerState; game_invite с plugin_id+version (§9.4 шаг 5); шахматный пример chess.move/sequence_number/turn_id при переупорядочивании (§12.2). Критерии §12.2/§12.1.

**Срез 8.7 — Mesh-доставка APK.**
Обработка `plugin_manifest_request`/`plugin_manifest`/`plugin_missing` (wire-коды 9/10 уже есть): запрос списка плагинов у пира, передача APK как bulk-вложения (Wi-Fi Direct → BLE → gateway), сохранение в приватную директорию, диалог установки через системный установщик; вместе `plugin.json` (§17.6). Критерий §12.2: «APK передаётся через bulk-канал и предлагается установка».

**Срез 8.8 — Pipeline-заготовка (стык с этапом 15).**
validate-contract для нового IPC-контракта (проверка hostApiVersion, manifest-полей, запрета membership-типов); документация для шаблона. Критерий: CI-шаг проверки capability-манифеста (§16.6) воспроизводим на тестовом плагине.

Каждый срез — коммит + CI (сборки только в CI, AGENTS.md «Проектные ограничения»); UI-строки сразу EN+RU (AGENTS.md §2).

---

## 6. Открытые вопросы / риски для пользователя

- **OQ-1. AIDL vs ContentProvider/Bound-Service без AIDL.** Контракт 3.2 — черновик; спека (§9.5, §23.18) намеренно не фиксирует AIDL-контракт до этапа 19. Утвердить черновик как рабочий или зафиксировать только принципы до этапа 19?
- **OQ-2. Surface-мост.** Кандидаты: `SurfaceControlViewHost`/`SurfacePackage` (cross-process Surface) vs ActivityView (плагин как отдельная Activity без launcher). ActivityView требует, чтобы плагин был отдельным Activity-компонентом — формально это противоречит «Launcher Activity отсутствует» (§9.2)? Нет: Activity без LAUNCHER-интента — не launcher. Какой путь считать целевым для этапа 8-минимум?
- **OQ-3. `sendVote` в capability-манифесте.** §25.4 упоминает vote в блокировке, но §8 headless-API его не содержит. Включать ли vote как capability плагина вообще, или модерация — только из UI хоста?
- **OQ-4. «Isolated process».** Спека говорит «отдельный/isolated process». Для чужого APK естественен его собственный процесс (плагин сам владеет процессом); жёсткая Android-песочница (`android:isolatedProcess="true"`) для сервисного процесса чужого APK ограничивает bind-модели. Подтвердить трактовку: «изолированный» = отдельный процесс чужого APK + capability-брокер, без `isolatedProcess=true`.
- **OQ-5. DM-гейт.** Текущий `sendDm` в ChatScreen проверяет `isDmPeerBlocked` (блокировки DM-пары), а не ledger. Решение пользователя «DM не блокируются групповым мьютом» зафиксировано; нужно ли при этом *усилить* DM-путь какой-либо проверкой (например, бан в группе-источнике DM-контакта), или оставить как есть?
- **OQ-6. Версия host API.** Предложение: `hostApiVersion` — int (1, 2, …), `minHostVersion` — semver. Утвердить или использовать только semver?
- **Риск R1.** Device-приёмка модерации (этап 7) не выполнялась (CURRENT_STATUS) — срез 8.5 опирается на непроверенное на устройстве ядро; принять как есть или сначала device-приёмка?
- **Риск R2.** Этапы 7/8 по §11 пересекаются (этап 7 — «плагины игр», этап 19 — изоляция процесса); в плане 8.x изоляция ограничена минимально-необходимым объёмом для этапа 8 (полный мост — этап 19). Подтвердить, что это согласуется с §11.1.
- **Риск R3.** libGDX-плагины (§22.3) в первый срез не входят; подтвердим, что этап 8 покрывает только базовый стек Compose Canvas.

---

*Ссылки: спецификация — `docs/spec-v2.9.md` §8 (357–403), §9 (407–508), §11 (525–570), §12.2 (599–607), §12.6 (640–662), §16 (1126–1233), §17 (1235–1307), §22 (1471–1590), §23.18 (1818–1824), §25.4 (2050–2077); код — `core/src/moderation.rs` (262–270, 691–716), `core/src/types.rs` (41–49), `core/src/wire.rs` (173–174, 201–202), `android/app/src/main/java/com/hive/messenger/ui/chat/ChatScreen.kt` (1054–1062, 1225–1264), `android/app/src/main/AndroidManifest.xml`, `docs/CURRENT_STATUS.md` (522–545).*
