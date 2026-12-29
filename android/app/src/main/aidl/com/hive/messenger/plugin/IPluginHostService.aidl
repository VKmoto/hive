package com.hive.messenger.plugin;

import com.hive.messenger.plugin.ICapabilityBroker;
import com.hive.messenger.plugin.IPluginService;

/** Экспортированный handshake. Без launch-токена и совпадения вызывающего
 *  UID/пакета/сертификата возвращает null. Signature-permission отсутствует. */
interface IPluginHostService {
    ICapabilityBroker connect(in String pluginId, in String launchToken, in IPluginService callback);
}
