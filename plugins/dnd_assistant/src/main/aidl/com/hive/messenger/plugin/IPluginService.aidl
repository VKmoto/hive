package com.hive.messenger.plugin;

/** Callback в процесс плагина. Возвращает true только после принятия
 *  сообщения плагином; хост подтверждает доставку транспорту только тогда. */
interface IPluginService {
    boolean onPluginMessage(
        in String sessionId,
        in String fromPeerId,
        in String applicationType,
        in byte[] payload
    );
}
