// Conversation/message actions shared by the list, the chat header and message menus.
import { ask, message } from "@tauri-apps/plugin-dialog";
import type { ConversationSummary } from "../bindings";
import { commands, unwrap } from "./api";
import { reloadConversations } from "./conversations";
import { useApp } from "../stores/app";

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export async function markConversationRead(conversationId: number): Promise<boolean> {
  try {
    await unwrap(commands.markConversationRead(conversationId));
    void reloadConversations();
    return true;
  } catch (e) {
    await message(`既読にできませんでした: ${errorText(e)}`, { title: "Qivmi", kind: "error" });
    return false;
  }
}

/** Ask, then move every message of the conversation to the Gmail trash. */
export async function trashConversation(c: ConversationSummary): Promise<boolean> {
  const name = c.peerName?.trim() || c.peerEmail;
  const ok = await ask(`${name} とのメールをすべてゴミ箱に移動しますか？\nGmail のゴミ箱から 30 日以内なら元に戻せます。`, {
    title: "会話を削除",
    kind: "warning",
    okLabel: "ゴミ箱に移動",
    cancelLabel: "キャンセル",
  });
  if (!ok) return false;
  try {
    await unwrap(commands.trashConversation(c.id));
    if (useApp.getState().selectedConversationId === c.id) useApp.getState().selectConversation(null);
    void reloadConversations();
    return true;
  } catch (e) {
    await message(`削除できませんでした: ${errorText(e)}`, { title: "Qivmi", kind: "error" });
    return false;
  }
}

/** Ask, then move one message to the Gmail trash. Returns true when it was removed. */
export async function trashMessage(messageId: number, conversationId: number): Promise<boolean> {
  const ok = await ask("このメールをゴミ箱に移動しますか？\nGmail のゴミ箱から 30 日以内なら元に戻せます。", {
    title: "メールを削除",
    kind: "warning",
    okLabel: "ゴミ箱に移動",
    cancelLabel: "キャンセル",
  });
  if (!ok) return false;
  try {
    await unwrap(commands.trashMessages([messageId]));
    // The backend removes a conversation whose last message was deleted.
    const still = await unwrap(commands.getConversation(conversationId)).then(() => true, () => false);
    if (!still && useApp.getState().selectedConversationId === conversationId) useApp.getState().selectConversation(null);
    void reloadConversations();
    return true;
  } catch (e) {
    await message(`削除できませんでした: ${errorText(e)}`, { title: "Qivmi", kind: "error" });
    return false;
  }
}
