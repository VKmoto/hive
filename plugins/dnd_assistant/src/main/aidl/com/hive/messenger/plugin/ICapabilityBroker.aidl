package com.hive.messenger.plugin;

/** Минимальный v1-срез: безопасный handshake и проверка живой сессии.
 *  send/sendDm/getHistory/requestInvitePicker/sendPlugin добавляются
 *  отдельными методами AIDL после реализации их серверных проверок. */
interface ICapabilityBroker {
    boolean ping();
    int getHostApiVersion();
    String getPluginId();
    String[] getGrants();
    String[] getPluginSessions();
    boolean sendPlugin(in String sessionId, in String applicationType, in byte[] payload);
    boolean sendDm(in String peerId, in byte[] payload);
    String getHistory(in String sessionId, in int limit);
    void disconnect();
}
