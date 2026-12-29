# PLUGIN HOST IPC CONTRACT — рабочий v1 (этап 8, §9/§23.18)

Статус: **предложение к утверждению для среза 8.1**; пользователь одобрил начало
этапа 8, но перечисленные ниже развилки OQ-1…OQ-6 требуют явного решения до
реализации соответствующего кода. Источник требований — `docs/spec-v2.9.md` §9, §23.18;
подробный аудит и модель угроз — [PLUGIN_HOST_IPC_AUDIT.md](PLUGIN_HOST_IPC_AUDIT.md).
Полный AIDL-мост рендера остаётся этапом 19; здесь фиксируется минимальный
безопасный контракт, который можно расширять только совместимо.

## 1. Рекомендуемые решения (OQ) — ожидают утверждения пользователя

- **OQ-1 — AIDL/Bound Service.** Используем черновик AIDL из аудита, версия
  контракта `hostApiVersion = 1`. Изменения только добавлением методов/полей.
- **OQ-2 — рендер.** Для v1 Activity без `LAUNCHER`-интента, показываемая хостом
  через `ActivityView`. Плагин рисует в собственном процессе; хост не получает
  его Compose-дерево и не загружает чужие классы в свой процесс.
- **OQ-3 — plugin vote.** Плагинам v1 **не выдаётся** capability голосования по
  модерации/членству. Голоса этих типов возможны только из UI хоста.
- **OQ-4 — isolated process.** «Изолированный» значит отдельный APK в своём
  процессе Android + Binder IPC + capability-брокер. Не ставим
  `android:isolatedProcess="true"` сервису плагина.
- **OQ-5 — DM.** Групповой мьют/бан не блокирует DM. Личный бан DM — только
  локальное решение владельца хоста (`isDmPeerBlocked`), не capability плагина.
- **OQ-6 — версии.** `hostApiVersion` — целое; `minHostVersion` — semver.
  Несовпадение API или слишком новый minHostVersion = отказ до bind/запуска.
- **R1.** Device-приёмка Mesh/модерации отложена пользователем; этап 8
  проверяется CI/тестами без заявления о device-приёмке.
- **R2.** Этап 8 реализует минимальный процессно-изолированный host/broker;
  полный мост рендера и песочницы до этапа 19 не расширяется.
- **R3.** Первый вертикальный срез поддерживает Compose Canvas/ActivityView
  плагины; libGDX и mesh-доставка APK — последующие срезы.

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

## 3. Минимальный IPC v1

- `PluginHostService` — bound service в основном процессе хоста с
  signature-permission и одноразовым capability-token.
- `IPluginService` (в процессе плагина): `getPluginInfo`, `onCreate(hostContext)`,
  `onResume`, `onPause`, `onDestroy`, `onGameMessage(groupId,peerId,type,payload)`.
- `ICapabilityBroker` (в процессе хоста): `send`, `sendDm`, `getHistory`,
  `sendGameInvite`, `getGrants`, `lastError`. `sendVote` исключён из v1 по OQ-3.
  `requestRuntimePermission`/камера отложены до отдельного среза §9.8.
- `PluginEventSink`: `onMessage`, `onPeerState`.
- Рендер v1: Activity плагина без LAUNCHER, отображаемая `ActivityView`; точный
  SurfacePackage/полный bridge — этап 19.
- Токен не логируется, перевыпускается при launch/restart; смерть Binder =
  закрыть ActivityView и очистить grant/token. Вызовы брокера ограничены
  тайм-аутом и лимитами размера payload.

## 4. Порядок реализации

1. **8.2** реестр/установка: `plugin.json` schema, проверка подписи, приватная
   директория/TOFU, список установленных, совместимость версий.
2. **8.3** `PluginHostService` + `ICapabilityBroker` + token/permission +
   whitelist типов, минимальный тестовый плагин-заглушка без игрового UI.
3. **8.4** эталонный плагин с ActivityView, тест lifecycle/death.
4. **8.5** moderation gate в broker с тестами: mute G блокирует PluginAction,
   read/DM разрешены; другая группа не блокируется; ledger-ошибка = отказ.
5. **8.6** Game API/high-priority typed payload и пример шахмат.
6. **8.7** mesh APK delivery (§9.6) — после стабилизации базового хоста.
7. **8.8** pipeline validation/шаблоны.

## 5. Критерии приёмки первого вертикального среза

- APK с неверным сертификатом/несовместимым `hostApiVersion`/`minHostVersion`
  не устанавливается/не запускается и получает понятную ошибку.
- Стороннее приложение без signature permission/token не биндится к хосту.
- Валидный тестовый плагин запускается из списка «Игры», его Activity
  отображается в ActivityView, уничтожение процесса плагина не роняет хост.
- Плагин без grant не может вызвать ни один broker-метод.
- При замьюченном self в G `send`/`sendGameInvite` возвращают отказ и ничего не
  попадает в outbox; `getHistory` разрешён; DM и другая группа H работают.
- Любая попытка membership/DAG/ключевого типа отклоняется.
- Rust/Android unit-тесты и CI зелёные; device-проверка не заявляется.
