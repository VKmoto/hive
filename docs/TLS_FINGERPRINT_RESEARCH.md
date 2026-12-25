# Браузерный TLS-отпечаток для WSS: исследование и варианты

Дата: 2026-12-25. Цель — помочь §14.4: интернет‑WSS Roy должен выглядеть как
обычный браузерный TLS/WebSocket, а не только использовать валидный
сертификат. Исследование не является заявлением, что отпечаток уже внедрён.

## 1. Что уже есть и чего не хватает

Текущий `WssTransport` на Android использует OkHttp 4.12 и системный
CA/Conscrypt. Это настоящий TLS с проверкой сертификата, ALPN и hostname, но
ClientHello, порядок расширений, GREASE, набор групп и HTTP‑заголовки — это
OkHttp/платформа, а не конкретный Chrome. Cronet и OkHttp — разные сетевые
стеки; «TLS валиден» ≠ «отпечаток Chrome».

Нужно подменить **только транспортный слой ниже нашего протокола**: кадры
`pad_internet_frame`, challenge‑response, ping/pong, topic и relay‑протокол
остаются прежними. Нельзя ради отпечатка отключать проверку сертификата.

## 2. Cronet: открытый код, но не готовая замена

Факты из исходников Chromium (проверено 2026-12-25):

- [Chromium mirror](https://github.com/chromium/chromium) — BSD‑3‑Clause,
  официальное зеркало, активно;
- в `net/features.gni` строка `enable_websockets = !is_cronet_build`:
  WebSocket/socket stream код отключён именно при сборке Cronet;
- в `components/cronet/android/api/src/org/chromium/net/CronetEngine.java`
  публичного `newWebSocket` API нет;
- [google/cronet-transport-for-okhttp](https://github.com/google/cronet-transport-for-okhttp)
  (Apache‑2.0) явно не поддерживает WebSocket;
- [CronetEngine docs](https://developer.android.com/develop/connectivity/cronet/reference/org/chromium/net/CronetEngine)
  описывают UrlRequest/HTTP, а не WebSocket.

**Возможно ли форкнуть/доработать?** Технически да: внутренности Chromium
имеют `net::WebSocketChannel`, а флаг сборки показывает, что код не
используется в Cronet. Но это не маленький патч:

1. включить WebSocket в Cronet GN‑сборке и проверить зависимость от
   `is_cronet_build`;
2. спроектировать публичный Java/Kotlin API и JNI/C++ слой (сейчас его нет);
3. поддерживать свои ABI/библиотеки и обновлять форк при обновлениях
   Chromium; собрать полный Chromium/Cronet на CI очень тяжело;
4. иметь отдельный сертификационный/security‑аудит изменённого TLS‑кода.

Вывод: путь возможен и лицензионно разрешён (BSD), но цена поддержки высока.
Не начинать с него, пока прототип на готовом стеке не провалился.

## 3. Современные варианты (актуальность на 25.12.2026)

### A. `wreq` 0.16.5 — Rust + BoringSSL — предпочтительный прототип

- [0x676e67/wreq](https://github.com/0x676e67/wreq): Apache‑2.0, активен
  25.12.2026; crates.io 0.16.5 опубликован 25.11.2026, ~2.9 млн скачиваний.
- заявляет точную эмуляцию TLS (BoringSSL), JA3/JA4, HTTP/2 и 100+ профилей
  через `wreq-util` (включая Safari26 и Chrome); README прямо упоминает сборку
  под Android с feature `prefix-symbols`;
- в crate есть feature `ws`, docs.rs содержит модуль `ws`, а RELEASE.md
  документирует WebSocket‑работы: `WebSocket::into_inner`, per‑request
  emulation, порядок заголовков;
- это Rust, значит потенциально встраивается в существующий Rust‑слой Roy, но
  требует BoringSSL/CMake для NDK, нового UniFFI/моста событий и проверки
  размера/времени сборки APK. Нельзя обещать успех до CI‑прототипа.

**Проверить на прототипе:** pinned `wreq 0.16.5`, `wreq-util` и `ws`; собрать
`aarch64-linux-android` в отдельном job; подключить к тестовому WSS и сверить
ClientHello с реальным Chrome (например, через локальный capture или
tls.peet.ws, без отправки секретов). Если compile/ABI/stream не сходится —
переходить к B.

### B. `lexiforest/curl-impersonate` v2.5.0 — готовые Android‑библиотеки

- [lexiforest/curl-impersonate](https://github.com/lexiforest/curl-impersonate)
  MIT, активный форк (2.9k★), релиз **v2.5.0 — 23.12.2026**;
- в релизе есть `libcurl-impersonate-v2.5.0.aarch64-linux-android.tar.gz`,
  `armv7-linux-android`, `x86_64-linux-android` (и другие платформы);
- документация релиза/форка упоминает поддержку WebSocket; Chromium‑подобные
  профили, включая Android Chrome профили;
- плюс: зрелый C API/libcurl, можно обернуть JNI и вызывать из Android;
- минус: нативные `.so` на ABI, JNI‑связка, сборка/поддержка своих binaries,
  проверка CA‑проверки и обработки бинарных WebSocket frames. Это не «одна
  Gradle dependency», а отдельная интеграция.

Это лучший fallback, если Rust wreq не соберётся под Android или не даст
нужный streaming API.

### C. `refraction-networking/utls` + gorilla/websocket — Go AAR

- [utls](https://github.com/refraction-networking/utls): BSD‑3‑Clause, 2.67k★,
  активен 18.11.2026; настраивает ClientHello (Chrome/Firefox/Safari и др.);
- сам по себе WebSocket не предоставляет; с gorilla/websocket комбинируют
  через `NetDialTLSContext`/`UClient` (см. обсуждение
  [issue #243](https://github.com/refraction-networking/utls/issues/243));
- на Android понадобится gomobile/AAR или Go native library + JNI; в APK
  появится Go runtime/размер, а поддержка обновлений отпечатков делится на
  uTLS и Go‑стек. Готового AAR «из коробки» в этом исследовании не
  подтверждено.

Можно рассматривать как второй независимый прототип, но не как первую
интеграцию для Rust/Android Roy.

### D. Прочие

- [bogdanfinn/tls-client](https://github.com/bogdanfinn/tls-client) (Go,
  BSD‑3, активен 18.12.2026) — хорош для HTTP‑клиентов с отпечатком, но
  встроенный WebSocket‑API в этом обзоре не подтверждён; не выбирать без
  проверки.
- `http-tls`/`koon`/`wreq-python` — Python/Node‑обёртки, полезны для
  лабораторной проверки ClientHello, но не нативный Android‑транспорт.
- старый `lwthiker/curl-impersonate` (последний push 2024) — не брать:
  активный форк lexiforest новее и имеет Android‑релизы.

## 4. Рекомендуемый порядок работ

1. **Сначала маленький изолированный PoC wreq 0.16.5 + ws на Android NDK CI**,
   не меняя рабочий OkHttp по умолчанию. Проверить: сборка 4 ABI/минимум
   arm64+armv7, размер, CA verify, websocket handshake/frame, обновление
   профиля Chrome, отсутствие регрессии battery/streams.
2. Измерить отпечаток против реального Chrome на отдельном стенде: TLS
   ClientHello/JA3/JA4 + ALPN + HTTP header case/order; не заявлять «Chrome»
   по одному названию профиля.
3. Только после успеха включать feature‑флагом, оставив OkHttp fallback **не
   insecure**: fallback разрешён только как альтернативный валидный TLS‑стек,
   без «пропустить сертификат».
4. Если wreq не собирается/не проходит Android — прототип B
   `curl-impersonate v2.5.0` (JNI). Форк Cronet — только если нужен именно
   Chromium‑сетевой стек и есть ресурс на долгосрочную поддержку форка.

## 5. Критерии приёмки перед заявлением о DPI‑маскировке

- валидный публичный сертификат и hostname-check включены;
- отпечаток совпадает с зафиксированным Chrome профилем на выбранной дате,
  а не просто «не OkHttp»;
- WebSocket upgrade, ping/pong, binary frames и reconnect работают через
  новый стек;
- есть тесты против публичного relay (с отключённой зависимостью от одного
  TI), логи без секретов, отсутствие silent fallback на HTTP;
- отдельно записать, что отпечаток меняется со временем и требует
  обновления профилей.

## 6. Результат первого PoC wreq (2026-12-25)

Изолированный crate `spikes/wreq-prototype` и workflow
`.github/workflows/wreq-prototype.yml` (не входит в основной CI/APK) проверили
самый рискованный технический вопрос — собирается ли BoringSSL/WebSocket под
Android NDK. Использованы pinned `wreq 0.16.5`, `wreq-util 0.2.1`,
`Emulation::Chrome149`, features `ws`, `tokio-rt`, `webpki-roots`,
`prefix-symbols`; подписи/auth используют существующий `roy-core`, а не
самодельную криптографию.

CI run `51773611219` (commit `299bd53`):

- **host:** release‑сборка BoringSSL завершилась; реальный публичный relay дал
  `WREQ_WSS_OPEN → WREQ_AUTH_OK → WREQ_PONG_OK → WREQ_SUBSCRIBED →
  WREQ_PUBLISHED_OK delivered=0 → WREQ_PROBE_COMPLETE`. Это подтверждает
  совместимость wreq/BoringSSL WebSocket с нашим padded protocol и
  challenge‑response. Один клиент, поэтому delivered=0 ожидаем;
- **Android:** cargo‑ndk 4.1.2, NDK 27.0.12077973, target
  `aarch64-linux-android`, API 26. Сборка успешна; `file` показывает
  `ELF 64-bit LSB pie executable, ARM aarch64`, интерпретатор
  `/system/bin/linker64`, Android 26, NDK r27. Release‑бинарник **11 MB без
  strip** (это размер standalone probe, а не прирост production APK);
  тёплая CI‑сборка target заняла около 4 минут.

Что PoC **не** доказывает: запуск на реальном Android‑устройстве, JNI/UniFFI
интеграцию, отсутствие конфликтов символов в APK, размер библиотеки после
strip/упаковки, соответствие JA3/JA4/H2 реальному Chrome 149 или работу
heartbeat/reconnect после замены OkHttp. Эти пункты остаются следующими
шагами; заявлять DPI‑маскировку завершённой нельзя.

## 7. Что фактически выдал Chrome149-профиль

В CI run `51775831690` (host job) дополнительный бинарник `fingerprint`
сделал HTTPS‑запрос через тот же `wreq`/BoringSSL к
`https://tls.peet.ws/api/all`. Получено:

```text
HTTP/h2
JA3 hash: f880b1606f5bb299af7eb565163581e1
JA4:      t13d1516h2_8daaf6152771_d8a2da3f94cd
Peetprint hash: 1d4ffe9b0e34acac0bd883fa7f79d7b5
User-Agent: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ... Chrome/149.0.0.0 ...
```

Это измерение реально отправленного ClientHello/HTTP2, а не только название
профиля. Однако оно ещё не сравнено с захватом настоящего Chrome 149 на
контролируемом стенде; echo‑сервис также видит публичный IP CI, поэтому
методику сравнения нужно закрепить до заявлений о совпадении. Для WSS
используется HTTP/1.1 Upgrade, поэтому отдельно нужно проверить заголовки
именно WebSocket handshake, не только HTTP/2 fingerprint.

## 8. wreq/BoringSSL выполнен на реальном Infinix (2026-12-25)

Android arm64‑бинарники `wreq-prototype` и `fingerprint` опубликованы CI
artifact `wreq-android-arm64-probes` (run `51796996571`) вместе с
`libc++_shared.so` из NDK. После push через ADB и запуска с
`LD_LIBRARY_PATH=/data/local/tmp/roy-wreq`:

```text
WREQ_WSS_OPEN wss://relay.aikeybot.ru/roy
WREQ_AUTH_OK
WREQ_PONG_OK
WREQ_SUBSCRIBED
WREQ_PUBLISHED_OK delivered=0
WREQ_PROBE_COMPLETE
exit=0
```

То есть wreq + BoringSSL + `ws` реально работают на Android 13/Infinix,
проходят системный DNS/TCP/TLS к публичному relay, challenge‑response
Roy и padded WebSocket‑протокол. Это ещё standalone ARM64 ELF, не JNI/APK.

`fingerprint` на устройстве вернул HTTP/2 h2, User‑Agent Chrome/149 и:

- JA4 `t13d1516h2_8daaf6152771_d8a2da3f94cd` — совпал между двумя
  запусками на устройстве и host‑прогоном;
- Peetprint `1d4ffe9b0e34acac0bd883fa7f79d7b5` — также стабилен и совпал с
  host;
- JA3 hash отличался между последовательными device‑запусками
  (`a4d5bafd…`, затем `6dc6272d…`); у host также был другой JA3 при том же
  JA4. Вероятное объяснение — BoringSSL permute extensions; для сравнения
  профилей использовать JA4/Peetprint и/или контролируемый capture, а не
  единственное значение JA3.

Размеры артефактов того же CI run: `wreq-prototype` 10.7 MB,
`fingerprint` 8.7 MB, `libc++_shared.so` 1.8 MB (release, без strip
исполняемых; это не прирост APK). До интеграции надо заменить отдельные
бинарники JNI/UniFFI библиотекой, проверить strip/ABI и сравнить с
захватом настоящего Chrome 149. Заявлять завершённую DPI‑маскировку пока
нельзя.

## 9. JNI‑прототип внутри процесса Android (2026-12-25)

Добавлен отдельный `spikes/wreq-jni` (cdylib) с JNI‑символом
`Java_com_hive_messenger_transport_WreqNative_probe`, Kotlin‑обёртка
`WreqNative.probe(host)` и debug‑триггер MainActivity
`--ez roy_wreq_probe true`. Штатный OkHttp/WssTransport не изменён; вызов
идёт только при debug extra.

CI собрал `libroy_wreq_jni.so` 15.3 MB (arm64, release) и `libc++_shared.so`
1.8 MB. На Infinix APK `2481f61` установлен, библиотеки через `run-as`
положены в `/data/user/0/com.hive.messenger/files`. Logcat процесса Roy:

```text
nativeloader: Load /data/user/0/com.hive.messenger/files/libroy_wreq_jni.so ...
  using class loader ns ... ok
I/RoyWreq: native JNI probe:
  WREQ_AUTH_OK WREQ_PONG_OK WREQ_SUBSCRIBED WREQ_PUBLISHED_OK WREQ_PROBE_COMPLETE
```

То есть Kotlin → JNI → Rust wreq/BoringSSL → WebSocket → публичный relay
работает в процессе Android‑приложения. Это ещё НЕ production‑интеграция:
библиотека не упакована в APK, загружается из writable app files (Android
предупреждает `Attempt to load writable file ... will throw on a future
Android version`), probe не заменяет `WssTransport`, нет JNI‑API для
потокового send/receive/reconnect, нет всех ABI. Следующий шаг — упаковать
cdylib в `jniLibs/nativeLibraryDir`, оформить полноценный engine и перевести
Transport на него после измерения/сравнения fingerprint.

### 9.1 Упаковка в jniLibs (commit `882a8c2`)

Debug‑job теперь собирает `spikes/wreq-jni` и кладёт arm64
`libroy_wreq_jni.so` + `libc++_shared.so` в `android/app/src/main/jniLibs`.
`WreqNative` загружает их через `System.loadLibrary`, без writable filesDir.
APK вырос с ~30.6 до 36.5 MB (сжатый artifact, debug).

На Infinix после чистой установки и запуска с `--ez roy_wreq_probe true`:

```text
nativeloader: Load /data/app/.../base.apk!/lib/arm64-v8a/libroy_wreq_jni.so ... ok
I/RoyWreq: native JNI probe:
  WREQ_AUTH_OK WREQ_PONG_OK WREQ_SUBSCRIBED WREQ_PUBLISHED_OK WREQ_PROBE_COMPLETE
```

Предупреждения `Attempt to load writable file` больше нет. Но это всё ещё
debug‑прототип: только arm64, release job библиотеку не упаковывает,
`WssTransport` не переключён, потокового JNI API нет. Следующий этап —
production‑упаковка всех ABI/engine.

### 9.2 Fingerprint из JNI внутри процесса Roy (commit `f9c3c21`)

В тот же cdylib добавлен `WreqNative.fingerprint()` (debug extra
`roy_wreq_fingerprint`), измеряющий фактически отправленный TLS/HTTP2
профиль через `tls.peet.ws`. На Infinix в процессе Roy (pid 5612):

```text
HTTP="h2"
JA4="t13d1516h2_8daaf6152771_d8a2da3f94cd"
PEETPRINT="1d4ffe9b0e34acac0bd883fa7f79d7b5"
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ... Chrome/149.0.0.0 Safari/537.36"
```

JA4 и Peetprint совпали с host‑измерением и standalone‑запуском на Android.
UI при этом не закрывался: обычный MainActivity оставался активным, probe
выполнялся в фоновом потоке. Это подтверждает Chrome149 fingerprint именно
из JNI/приложения. Но `fingerprint()` — отдельный запрос, а штатный WSS
транспорт всё ещё OkHttp; поэтому DPI‑маскировка обычного канала ещё не
включена.

### 9.3 Обновление: штатный транспорт переключён на wreq (commit `9477329`)

Предыдущие оговорки о debug‑probe и OkHttp относятся к промежуточным
ревизиям. В `349256c` `WssTransport` переключён на `WreqSocket.kt`, который
работает поверх потокового JNI‑движка `spikes/wreq-jni`:

- Rust: один разделяемый Tokio runtime на процесс, каждая WebSocket‑сессия
  имеет handle; команды sendText/sendBinary/closeSocket неблокирующие,
  события Open/Text/Binary/Closed/Error забирает `poll(handle, timeout)`
  (Condvar в native, без busy‑poll);
- Kotlin: фоновый поток `RoyWreqPoll` передаёт события в `WssTransport`;
  auth/ping/heartbeat/reconnect/jitter/subscribe/publish остались в проверенной
  Kotlin‑логике. OkHttp WebSocket для WSS больше не используется;
- Chrome149‑профиль применяется в native WSS handshake (`wreq::websocket…
  emulation(Chrome149)`), а не только в отдельном fingerprint probe.

Упаковка: job `wreq JNI all Android ABIs` собирает cdylib для arm64-v8a,
armeabi-v7a, x86 и x86_64 и отдаёт artifact в debug и release APK. В
debug APK `9477329` подтверждены все четыре `libroy_wreq_jni.so` +
`libc++_shared.so`; debug ~54 MB, signed release ~47 MB (сжатые artifacts).

Устройство Infinix X6837, свежая установка `9477329` (pid 19613):

```text
RoyWss connecting host=relay.aikeybot.ru port=443
RoyWss TLS/WebSocket established
RoyWss auth sent
RoyWss authenticated
RoyWss subscribe sent
RoyWss subscription acknowledged
RoyWss publish queued bytes=16384 jitter=482ms
RoyWss publish acknowledged
```

На предыдущем arm64‑APK `349256c` через этот же потоковый канал прошли
heartbeat sent/acknowledged (два цикла) и реальное пользовательское TEXT
сообщение `Native wreq stream works` (bytes=3541, publish acknowledged,
UI bubble `✓`; `artifacts/device-roy-wreq-stream-text.png`). То есть это уже
не отдельный probe, а штатный интернет‑транспорт.

Что ещё не доказано: двусторонний DELIVERY_ACK на двух Android, длительная
работа/переподключение под сменой сети, все ABI на живых устройствах (кроме
arm64), сравнение ClientHello с реальным Chrome 149 и WSS HTTP/1.1 handshake
fingerprint. Нельзя объявлять DPI‑неуязвимость «доказанной» только по
JA4/Peetprint отдельного запроса.
