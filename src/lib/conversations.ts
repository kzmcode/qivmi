import { commands, unwrap } from "./api";
import { useApp } from "../stores/app";

let seq = 0;

/** Reload the conversation list for the current account with the current filter. */
export async function reloadConversations() {
  const { currentAccountId, listFilter, setConversations } = useApp.getState();
  if (!currentAccountId) return;
  const my = ++seq;
  try {
    const list = await unwrap(
      commands.listConversations(currentAccountId, { filter: listFilter.trim() || null }),
    );
    if (my === seq && useApp.getState().currentAccountId === currentAccountId) setConversations(list);
  } catch {
    /* keep the old list */
  }
}

export async function reloadAccounts() {
  try {
    useApp.getState().setAccounts(await unwrap(commands.listAccounts()));
  } catch {
    /* ignore */
  }
}
