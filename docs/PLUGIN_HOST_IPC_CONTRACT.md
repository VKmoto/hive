# PLUGIN HOST IPC CONTRACT — рабочий v1 (этап 8, §9/§23.18)

Статус: **все решения OQ-1…OQ-6 утверждены пользователем 29.12.2026**.
Источник требований — `docs/spec-v2.9.md` §9, §23.18; дополнительное требование
пользователя — отдельный основной канал «плагин ↔ плагин через Roy».
подробный аудит и модель угроз — [PLUGIN_HOST_IPC_AUDIT.md](PLUGIN_HOST_IPC_AUDIT.md).
Полный AIDL-мост рендера остаётся этапом 19; здесь фиксируется минимальный
безопасный контракт, который можно расширять только совместимо.

## 1. Решения по развилкам

- **OQ-1 — УТВЕРЖДЕНО (вариант А): AIDL/Bound Service.** Используем черновик AIDL из аудита, версия
  контракта `hostApiVersion = 1`. Изменения только добавлением методов/полей.
- **OQ-2 — УТВЕРЖДЕНО (вариант 2А): SurfaceControlViewHost.** Первоначальная рекомендация ActivityView была
  ошибочной: `android.app.ActivityView` — скрытый/system/test API, не входит в
  публичный SDK и не подходит обычному приложению. Исправленная рекомендация:
  публичный `SurfaceControlViewHost` (API 30+, Android 11+) и `SurfacePackage`
  в `SurfaceView`; плагин сам inflate-ит View и рендерит в своём процессе, хост
  не получает его Compose-дерево. Для Android 10 и ниже (API 26–29) — явный
  отказ от встроенного рендера с понятным сообщением; скрытые API и отдельный
  небезопасный путь не используются.
- **OQ-3 — УТВЕРЖДЕНО (вариант А): plugin vote запрещён.** Плагин не является
  личностью: capability голосования по модерации/членству не выдаётся, выбор
  плагина судьёй запрещён. Голоса возможны только из UI хоста.
- **OQ-4 — УТВЕРЖДЕНО (вариант А): isolated process.** «Изолированный» значит отдельный APK в своём
  процессе Android + Binder IPC + capability-брокер. Не ставим
  `android:isolatedProcess="true"` сервису плагина.
- **OQ-5 — УТВЕРЖДЕНО (вариант А): DM.** Групповой мьют/бан не блокирует DM. Личный бан DM — только
  локальное решение владельца хоста (`isDmPeerBlocked`), не capability плагина.
- **OQ-6 — УТВЕРЖДЕНО (вариант А): версии.** `hostApiVersion` — целое; `minHostVersion` — semver.
  Несовпадение API или слишком новый minHostVersion = отказ до bind/запуска.
- **R1.** Device-приёмка Mesh/модерации отложена пользователем; этап 8
  проверяется CI/тестами без заявления о device-приёмке.
- **R2.** Этап 8 реализует минимальный процессно-изолированный host/broker;
  полный мост рендера и песочницы до этапа 19 не расширяется.
- **R3.** Первый вертикальный срез поддерживает Compose Canvas плагины через
  выбранный мост рендера; libGDX и mesh-доставка APK — последующие срезы.

## 2. Граница безопасности

1. Плагин объявляет `plugin_id`, `version`, `hostApiVersion`, `minHostVersion`,
   `signing_cert_sha256` и `capabilities` в `plugin.json`.
2. Хост до установки/запуска сверяет подпись APK с сертификатом паспорта,
   TOFU/пиннинг обновления и совместимость версий. Несовпадение = отказ.
3. Плагин не имеет доступа к `Transport`, outbox, Storage, ключам, DAG,
   `ModerationLedger` и membership-событиям. Все действия — через
   `ICapabilityBroker` хоста.
4. Брокер разрешает только пересечение: объявлено в манифесте ∩ поддерживается
   хостом ∩ выдано пользовательским grant. Всё остальное отклоняется.
5. `send`, `sendGameInvite` и любое групповое действие проходят
   `allows_capability(group, selfPeerId, PluginAction, now)` до шифрования/outbox.
   Активный мьют/бан этой группы = отказ fail-closed. `getHistory`/onMessage
   (read) разрешены по §25.4.
6. `sendDm` проверяет только локальный личный DM-бан и доступность ключа пары;
   групповой мьют не применяется.
7. Типы membership/DAG/ключей (JOIN, LEAVE, REMOVE, VOTE, ROTATE, SEND_DAG_SYNC,
   PUBLIC_KEY_EXCHANGE, SENDER_KEY_DISTRIBUTION и т.п.) в whitelist брокера не
   входят никогда.
8. Любая ошибка проверки, версии, подписи, ledger или процесса = отказ с явной
   ошибкой; без открытых fallback'ов.

## 2A. Основной канал: плагин ↔ плагин через Roy

Плагинам не нужны права `send` (в чат группы) или `sendDm` для общения друг с
другом. Это отдельный тип сообщений и отдельная capability:

- новый зарезервированный `MessageType::PluginPeer` (отдельный стабильный
  wire-код, приоритет high, не отображается как обычный пузырь чата);
- `ICapabilityBroker.sendPlugin(groupId, targetPluginId, channelId, type, payload)`;
- доставка получателю через `IPluginService.onPluginMessage(groupId, fromPeerId,
  fromPluginId, channelId, type, payload)`;
- capability-манифест: отдельные `sendPlugin`/`onPluginMessage` в engine; они
  не требуют группового `send` или `sendDm`;
- Roy подставляет `fromPluginId` из аутентифицированного Binder-контекста
  плагина; плагин не может назваться чужим `plugin_id`;
- конверт `PluginPeer` содержит schema_version, source_plugin_id,
  target_plugin_id, channel_id, application `type` и payload; хост-получатель
  расшифровывает штатным групповым ключом, проверяет подпись и доставляет
  только установленному плагину с grant и совпадающим `target_plugin_id`;
- сообщения плагин↔плагин хранятся в отдельном plugin-канале/журнале, а не в
  пользовательской ленте чата. Обычные `send`/`sendDm` остаются опциональными
  возможностями для игр, которым нужен видимый чат;
- групповой мьют/бан в G блокирует исходящие `sendPlugin` в G (действие
  плагина порождает сообщение другим участникам группы); локальное
  взаимодействие плагинов на одном устройстве возможно без сети. DM и другие
  группы не блокируются; личный DM-бан не является запретом plugin-peer;
- payload ограничен лимитами хост-брокера; ошибки, несовпадение версии или
  отсутствие получателя возвращаются явным статусом, без молчаливой подмены
  на обычный чат.

## 3. Минимальный IPC v1

- `PluginHostService` — bound service в основном процессе хоста с
  signature-permission и одноразовым capability-token.
- `IPluginService` (в процессе плагина): `getPluginInfo`, `onCreate(hostContext)`,
  `onResume`, `onPause`, `onDestroy`, `onPluginMessage(groupId,fromPeerId,
  fromPluginId,channelId,type,payload)`, `onGameMessage(groupId,peerId,type,payload)`.
- `ICapabilityBroker` (в процессе хоста): `send`, `sendDm`, `getHistory`,
  `sendPlugin`, `sendGameInvite`, `getGrants`, `lastError`. `sendVote` исключён из v1 по OQ-3.
  `requestRuntimePermission`/камера отложены до отдельного среза §9.8.
- `PluginEventSink`: `onMessage`, `onPeerState`.
- Рендер v1: public `SurfaceControlViewHost` + `SurfacePackage` в `SurfaceView`
  (API 30+, Android 11+); на API 26–29 встроенный рендер явно недоступен.
  ActivityView отклонён как скрытый API.
- Токен не логируется, перевыпускается при launch/restart; смерть Binder =
  закрыть SurfaceView, освободить SurfacePackage и очистить grant/token.
  Вызовы брокера ограничены тайм-аутом и лимитами размера payload.

## 4. Порядок реализации

1. **8.2** реестр/установка: `plugin.json` schema, проверка подписи, приватная
   директория/TOFU, список установленных, совместимость версий.
2. **8.3** `PluginHostService` + `ICapabilityBroker` + token/permission +
   whitelist типов, минимальный тестовый плагин-заглушка без игрового UI.
3. **8.4** эталонный плагин с выбранным мостом рендера, тест lifecycle/death.
4. **8.5** moderation gate в broker с тестами: mute G блокирует PluginAction,
   read/DM разрешены; другая группа не блокируется; ledger-ошибка = отказ.
5. **8.6** основной `PluginPeer` канал (локально и через группу, отдельный
   plugin-журнал) + опциональные Game API/чат и пример шахмат.
6. **8.7** mesh APK delivery (§9.6) — после стабилизации базового хоста.
7. **8.8** pipeline validation/шаблоны.

## 5. Критерии приёмки первого вертикального среза

- APK с неверным сертификатом/несовместимым `hostApiVersion`/`minHostVersion`
  не устанавливается/не запускается и получает понятную ошибку.
- Стороннее приложение без signature permission/token не биндится к хосту.
- Валидный тестовый плагин запускается из списка «Игры», его View отображается
  выбранным публичным мостом рендера, уничтожение процесса плагина не роняет хост.
- Плагин без grant не может вызвать ни один broker-метод.
- При замьюченном self в G `send`/`sendGameInvite` возвращают отказ и ничего не
  попадает в outbox; `getHistory` разрешён; DM и другая группа H работают.
- Любая попытка membership/DAG/ключевого типа отклоняется.
- Плагин A отправляет `PluginPeer` плагину B без прав `send`/`sendDm`; Roy
  доставляет по Binder только B и не показывает сообщение в чате. Чужой
  `fromPluginId`, отсутствующий grant/получатель отклоняются. При мьюте в G
  исходящий `sendPlugin` в G запрещён; локальный plugin↔plugin и другая группа
  работают.
- Rust/Android unit-тесты и CI зелёные; device-проверка не заявляется.
