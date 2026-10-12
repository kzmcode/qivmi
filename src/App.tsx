import { useCallback, useEffect, useRef, useState } from "react";
import type { SetupStatus } from "./bindings";
import { commands, unwrap } from "./lib/api";
import { useAppEvents } from "./lib/events";
import { useApp } from "./stores/app";
import { AccountSwitcher } from "./components/AccountSwitcher/AccountSwitcher";
import { ChatView } from "./components/ChatView/ChatView";
import { Modal } from "./components/common/Modal";
import { ComposeIcon, GearIcon, SearchIcon } from "./components/common/Icons";
import { NewMessageComposer } from "./components/Composer/NewMessageComposer";
import { ConversationList } from "./components/ConversationList/ConversationList";
import { Onboarding } from "./components/Onboarding/Onboarding";
import { SearchPanel } from "./components/Search/SearchPanel";
import { SettingsPanel } from "./components/Settings/SettingsPanel";

const MIN_W = 220;
const MAX_W = 400;
const clampW = (w: number) => Math.min(MAX_W, Math.max(MIN_W, w));

function ToolButton({ title, onClick, children }: { title: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      title={title}
      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-text-sub hover:bg-black/5 hover:text-accent dark:hover:bg-white/10"
      onClick={onClick}
    >
      {children}
    </button>
  );
}

export default function App() {
  useAppEvents();
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const accounts = useApp((s) => s.accounts);
  const accountId = useApp((s) => s.currentAccountId);
  const selectedId = useApp((s) => s.selectedConversationId);
  const overlay = useApp((s) => s.overlay);
  const setOverlay = useApp((s) => s.setOverlay);
  const settings = useApp((s) => s.settings);
  const updateAvailable = useApp((s) => s.updateAvailable);

  const loadStatus = useCallback(async () => {
    try {
      const st = await unwrap(commands.getSetupStatus());
      setStatus(st);
      useApp.getState().setAccounts(st.accounts);
    } catch {
      setStatus({ client: null, accounts: [], gcloudAvailable: false });
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  // Sidebar width (persisted via settings).
  const [width, setWidth] = useState(280);
  const widthInit = useRef(false);
  useEffect(() => {
    if (settings && !widthInit.current) {
      widthInit.current = true;
      if (settings.sidebarWidth) setWidth(clampW(settings.sidebarWidth));
    }
  }, [settings]);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const persistWidth = (w: number) => {
    clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(async () => {
      const cur = useApp.getState().settings;
      if (!cur || cur.sidebarWidth === w) return;
      const next = { ...cur, sidebarWidth: w };
      useApp.getState().setSettings(next);
      try {
        await unwrap(commands.updateSettings(next));
      } catch {
        /* ignore */
      }
    }, 300);
  };
  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = width;
    let last = startW;
    const move = (ev: PointerEvent) => {
      last = clampW(startW + ev.clientX - startX);
      setWidth(last);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      persistWidth(last);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };

  const ready = !!status && !!status.client && accounts.length > 0;

  // Keyboard shortcuts.
  useEffect(() => {
    if (!ready) return;
    const onKey = (e: KeyboardEvent) => {
      const st = useApp.getState();
      if (e.key === "Escape" && st.overlay !== "none") {
        st.setOverlay("none");
        return;
      }
      if (!e.metaKey || e.ctrlKey || e.altKey) return;
      const k = e.key.toLowerCase();
      const map: Record<string, "search" | "compose" | "settings"> = { f: "search", n: "compose", ",": "settings" };
      const target = map[k];
      if (target) {
        e.preventDefault();
        st.setOverlay(st.overlay === target ? "none" : target);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ready]);

  if (!status) return <div className="h-full bg-bg-chat" />;

  if (!ready) {
    return (
      <div className="h-full bg-bg-chat">
        <div data-tauri-drag-region className="absolute inset-x-0 top-0 z-10 h-7" />
        <Onboarding
          status={{ ...status, accounts }}
          onDone={() => {
            void loadStatus();
          }}
        />
      </div>
    );
  }

  const close = () => setOverlay("none");

  return (
    <div className="flex h-full">
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 z-10 h-7" />

      <aside className="sidebar-material relative flex shrink-0 flex-col pt-7" style={{ width }}>
        <div className="flex items-center gap-0.5 px-2 pb-2 pt-1">
          <AccountSwitcher />
          <ToolButton title="検索 (⌘F)" onClick={() => setOverlay("search")}>
            <SearchIcon />
          </ToolButton>
          <ToolButton title="新規メッセージ (⌘N)" onClick={() => setOverlay("compose")}>
            <ComposeIcon />
          </ToolButton>
          <ToolButton title="設定 (⌘,)" onClick={() => setOverlay("settings")}>
            <GearIcon />
          </ToolButton>
        </div>
        <div className="min-h-0 flex-1">
          <ConversationList />
        </div>
        <div
          className="absolute -right-[3px] top-0 z-20 h-full w-[6px] cursor-col-resize"
          onPointerDown={startResize}
          onDoubleClick={() => {
            setWidth(280);
            persistWidth(280);
          }}
        />
      </aside>

      <main className="flex min-w-0 flex-1 flex-col border-l border-separator bg-bg-chat pt-7">
        {updateAvailable && (
          <div className="shrink-0 bg-selected px-4 py-2 text-center text-[13px]">
            新しいバージョンがインストールされています。ターミナルで <code className="rounded bg-black/10 px-1 dark:bg-white/10">quiv install-app</code> を実行してください
          </div>
        )}
        <div className="min-h-0 flex-1">
          {selectedId != null ? (
            <div key={selectedId} className="anim-crossfade h-full">
              <ChatView conversationId={selectedId} />
            </div>
          ) : (
            <div className="flex h-full items-center justify-center text-[14px] text-text-sub">
              会話を選択してください
            </div>
          )}
        </div>
      </main>

      {overlay === "search" && accountId && (
        <Modal onClose={close} top>
          <SearchPanel accountId={accountId} onClose={close} />
        </Modal>
      )}
      {overlay === "compose" && accountId && (
        <Modal onClose={close}>
          <NewMessageComposer accountId={accountId} onClose={close} />
        </Modal>
      )}
      {overlay === "settings" && (
        <Modal onClose={close} width={560}>
          <SettingsPanel onClose={close} />
        </Modal>
      )}
    </div>
  );
}
