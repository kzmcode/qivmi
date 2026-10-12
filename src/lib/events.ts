import { useEffect } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { commands, events, unwrap } from "./api";
import { reloadAccounts, reloadConversations } from "./conversations";
import { useApp } from "../stores/app";

/** Subscribe to backend events and load initial sync/settings/update state. */
export function useAppEvents() {
  useEffect(() => {
    const un: Promise<UnlistenFn>[] = [
      events.accountsChangedEvent.listen(() => void reloadAccounts()),
      events.conversationsChangedEvent.listen((e) => {
        if (e.payload.accountId === useApp.getState().currentAccountId) void reloadConversations();
      }),
      events.syncStatusEvent.listen((e) => useApp.getState().setSyncStatus(e.payload)),
      events.openConversationEvent.listen((e) => {
        const st = useApp.getState();
        if (st.currentAccountId !== e.payload.accountId) st.setCurrentAccount(e.payload.accountId);
        useApp.getState().selectConversation(e.payload.conversationId);
      }),
    ];
    (async () => {
      try {
        (await unwrap(commands.getSyncStatus())).forEach((s) => useApp.getState().setSyncStatus(s));
      } catch {}
      try {
        useApp.getState().setSettings(await unwrap(commands.getSettings()));
      } catch {}
      try {
        const u = await unwrap(commands.checkAppUpdate());
        if (u) useApp.getState().setUpdateAvailable(u.installedVersion);
      } catch {}
    })();
    return () => {
      un.forEach((p) => p.then((f) => f()).catch(() => {}));
    };
  }, []);
}
