// Global UI state (Zustand). Server data lives in Rust; this only holds UI selection/view state
// plus small caches that several components share.
import { create } from "zustand";
import type { AccountInfo, ConversationSummary, Settings, SyncStatus } from "../bindings";

export type Overlay = "none" | "search" | "compose" | "settings";

interface AppState {
  accounts: AccountInfo[];
  currentAccountId: string | null;
  conversations: ConversationSummary[];
  selectedConversationId: number | null;
  /** When set, ChatView loads the page around this message and scrolls to it, then clears it. */
  jumpToMessageId: number | null;
  overlay: Overlay;
  settings: Settings | null;
  syncStatus: Record<string, SyncStatus>;
  /** Shown when the brew-installed version is newer than the running one. */
  updateAvailable: string | null;
  /** Conversation list search filter (name/address). */
  listFilter: string;
  setListFilter: (v: string) => void;

  setAccounts: (a: AccountInfo[]) => void;
  setCurrentAccount: (id: string | null) => void;
  setConversations: (c: ConversationSummary[]) => void;
  selectConversation: (id: number | null, jumpToMessageId?: number | null) => void;
  clearJump: () => void;
  setOverlay: (o: Overlay) => void;
  setSettings: (s: Settings) => void;
  setSyncStatus: (s: SyncStatus) => void;
  setUpdateAvailable: (v: string | null) => void;
}

export const useApp = create<AppState>((set) => ({
  accounts: [],
  currentAccountId: null,
  conversations: [],
  selectedConversationId: null,
  jumpToMessageId: null,
  overlay: "none",
  settings: null,
  syncStatus: {},
  updateAvailable: null,
  listFilter: "",
  setListFilter: (listFilter) => set({ listFilter }),

  setAccounts: (accounts) =>
    set((s) => ({
      accounts,
      currentAccountId:
        s.currentAccountId && accounts.some((a) => a.id === s.currentAccountId)
          ? s.currentAccountId
          : (accounts[0]?.id ?? null),
    })),
  setCurrentAccount: (id) => set({ currentAccountId: id, selectedConversationId: null, conversations: [] }),
  setConversations: (conversations) => set({ conversations }),
  selectConversation: (id, jumpToMessageId = null) =>
    set({ selectedConversationId: id, jumpToMessageId, overlay: "none" }),
  clearJump: () => set({ jumpToMessageId: null }),
  setOverlay: (overlay) => set({ overlay }),
  setSettings: (settings) => set({ settings }),
  setSyncStatus: (st) => set((s) => ({ syncStatus: { ...s.syncStatus, [st.accountId]: st } })),
  setUpdateAvailable: (updateAvailable) => set({ updateAvailable }),
}));
