# wreq Android prototype

Изолированный spike для этапа 5: проверить `wreq 0.16.5` с BoringSSL и
WebSocket (`ws`) как будущий браузерно-подобный TLS-транспорт Roy.

- не входит в `core`, relay, APK и основной CI;
- не меняет действующий OkHttp-транспорт;
- host-запуск использует реальный `wss://relay.aikeybot.ru/roy` и
  существующие функции `roy_core` для auth/padding;
- Android job проверяет только кросс-компиляцию `arm64-v8a`; это ещё не
  означает, что стек работает на устройстве.

Workflow: `.github/workflows/wreq-prototype.yml`. Запускается только при
изменении файлов spike или вручную (`workflow_dispatch`).

## Проверено в CI (2026-12-25, run 51773611219)

- host: public `wss://relay.aikeybot.ru/roy` →
  `WREQ_AUTH_OK → WREQ_PONG_OK → WREQ_SUBSCRIBED → WREQ_PUBLISHED_OK`;
- Android `arm64-v8a`, NDK 27, API 26: успешный ELF ARM aarch64 release;
- размер standalone бинарника 11 MB без strip — не размер прироста APK;
- на устройстве, через JNI/UniFFI и с измерением JA3/JA4 ещё не проверялось.
