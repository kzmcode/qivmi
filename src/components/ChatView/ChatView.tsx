import { useCallback, useEffect, useRef, useState } from "react";
import { Virtuoso } from "react-virtuoso";
import type { ConversationSummary, MessageCursor, MessagePage, MessageView } from "../../bindings";
import { commands, events, unwrap } from "../../lib/api";
import { reloadConversations } from "../../lib/conversations";
import { useApp } from "../../stores/app";
import { Avatar } from "../common/Avatar";
import { markConversationRead, trashConversation, trashMessage } from "../../lib/actions";
import { ContextMenu } from "../common/ContextMenu";
import { BellIcon, BellOffIcon, CheckAllIcon, TrashIcon } from "../common/Icons";
import { ReplyComposer } from "../Composer/ReplyComposer";
import { MessageBubble } from "./MessageBubble";

const PAGE = 50;
const START_INDEX = 1_000_000;

interface Loaded {
  messages: MessageView[];
  firstIndex: number;
  hasMoreBefore: boolean;
  hasMoreAfter: boolean;
  /** Remount key for Virtuoso (changes on jumps). */
  epoch: number;
  initial: { index: number | "LAST"; align: "center" | "end" };
}

const cursorOf = (m: MessageView): MessageCursor => ({ date: m.date, id: m.id });

function Spinner() {
  return <span className="inline-block h-4 w-4 animate-spin rounded-full border-2 border-separator border-t-accent" />;
}

function Header({ context }: { context?: { loadingOlder: boolean; noMore: boolean } }) {
  return (
    <div className="flex h-10 items-center justify-center text-[12px] text-text-sub">
      {context?.loadingOlder ? <Spinner /> : context?.noMore ? "これより前のメールはありません" : null}
    </div>
  );
}

const Footer = () => <div className="h-3" />;

export function ChatView({ conversationId }: { conversationId: number }) {
  const accountId = useApp((s) => s.currentAccountId)!;
  const jumpId = useApp((s) => s.jumpToMessageId);
  const fromList = useApp((s) => s.conversations.find((c) => c.id === conversationId));
  const [fetched, setFetched] = useState<ConversationSummary | null>(null);
  const conv = fromList ?? fetched;

  const [data, setData] = useState<Loaded | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [noMore, setNoMore] = useState(false);
  const [highlightId, setHighlightId] = useState<number | null>(null);
  const [freshIds, setFreshIds] = useState<Set<number>>(() => new Set());

  const dataRef = useRef<Loaded | null>(null);
  dataRef.current = data;
  const busyOlder = useRef(false);
  const loadedRef = useRef(false);

  useEffect(() => {
    if (!fromList) void unwrap(commands.getConversation(conversationId)).then(setFetched, () => {});
  }, [conversationId, fromList]);

  const init = (page: MessagePage, jumpTo: number | null) => {
    const idx = jumpTo != null ? page.messages.findIndex((m) => m.id === jumpTo) : -1;
    setNoMore(false);
    setFreshIds(new Set());
    setData((prev) => ({
      messages: page.messages,
      firstIndex: START_INDEX,
      hasMoreBefore: page.hasMoreBefore,
      hasMoreAfter: page.hasMoreAfter,
      epoch: (prev?.epoch ?? 0) + 1,
      initial: idx >= 0 ? { index: idx, align: "center" } : { index: "LAST", align: "end" },
    }));
  };

  // Initial load / jump to a message.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        if (jumpId != null) {
          const page = await unwrap(commands.getMessagesAround(jumpId));
          if (cancelled) return;
          loadedRef.current = true;
          init(page, jumpId);
          setHighlightId(jumpId);
          useApp.getState().clearJump();
        } else if (!loadedRef.current) {
          const page = await unwrap(commands.getMessages(conversationId, null, PAGE));
          if (cancelled) return;
          loadedRef.current = true;
          init(page, null);
        }
      } catch {
        if (!cancelled && !dataRef.current) {
          setData({ messages: [], firstIndex: START_INDEX, hasMoreBefore: false, hasMoreAfter: false, epoch: 1, initial: { index: "LAST", align: "end" } });
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [conversationId, jumpId]);

  useEffect(() => {
    if (highlightId == null) return;
    const t = setTimeout(() => setHighlightId(null), 1800);
    return () => clearTimeout(t);
  }, [highlightId]);

  const prepend = (page: MessagePage) => {
    setData((d) => {
      if (!d) return d;
      const have = new Set(d.messages.map((m) => m.id));
      const add = page.messages.filter((m) => !have.has(m.id));
      return { ...d, messages: [...add, ...d.messages], firstIndex: d.firstIndex - add.length, hasMoreBefore: page.hasMoreBefore };
    });
  };

  const loadOlder = useCallback(async () => {
    const d = dataRef.current;
    if (!d || busyOlder.current || noMore || d.messages.length === 0) return;
    busyOlder.current = true;
    setLoadingOlder(true);
    try {
      const before = cursorOf(d.messages[0]);
      if (!d.hasMoreBefore) {
        const n = await unwrap(commands.fetchOlderMessages(conversationId));
        if (n === 0) {
          setNoMore(true);
          return;
        }
      }
      const page = await unwrap(commands.getMessages(conversationId, before, PAGE));
      if (page.messages.length === 0) setNoMore(true);
      prepend(page);
    } catch {
      setNoMore(true);
    } finally {
      busyOlder.current = false;
      setLoadingOlder(false);
    }
  }, [conversationId, noMore]);

  const loadAfter = useCallback(async () => {
    const d = dataRef.current;
    if (!d || d.messages.length === 0) return;
    try {
      const page = await unwrap(commands.getMessagesAfter(conversationId, cursorOf(d.messages[d.messages.length - 1])));
      if (page.messages.length === 0) return;
      setData((cur) => {
        if (!cur) return cur;
        const have = new Set(cur.messages.map((m) => m.id));
        const add = page.messages.filter((m) => !have.has(m.id));
        if (add.length) setFreshIds((f) => new Set([...f, ...add.map((m) => m.id)]));
        return { ...cur, messages: [...cur.messages, ...add], hasMoreAfter: page.hasMoreAfter };
      });
    } catch {
      /* ignore */
    }
  }, [conversationId]);

  // Live updates.
  useEffect(() => {
    const un = events.messagesChangedEvent.listen(async (e) => {
      if (e.payload.conversationId !== conversationId) return;
      const d = dataRef.current;
      if (!d) return;
      const ids = e.payload.messageIds.length ? e.payload.messageIds : d.messages.map((m) => m.id);
      const known = new Set(d.messages.map((m) => m.id));
      const existing = ids.filter((id) => known.has(id));
      const hasNew = e.payload.messageIds.length === 0 || ids.some((id) => !known.has(id));
      if (existing.length) {
        try {
          const fresh = await unwrap(commands.getMessagesByIds(existing));
          const byId = new Map(fresh.map((m) => [m.id, m]));
          setData((cur) => (cur ? { ...cur, messages: cur.messages.map((m) => byId.get(m.id) ?? m) } : cur));
        } catch {
          /* ignore */
        }
      }
      if (hasNew) await loadAfter();
    });
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, [conversationId, loadAfter]);

  // Read sync (batched).
  const sentRead = useRef<Set<number>>(new Set());
  const pendingRead = useRef<Set<number>>(new Set());
  const readTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const scheduleRead = useCallback(() => {
    if (!document.hasFocus() || document.visibilityState !== "visible") return;
    for (const m of dataRef.current?.messages ?? []) {
      if (!m.isRead && !m.isOutgoing && !sentRead.current.has(m.id)) {
        sentRead.current.add(m.id);
        pendingRead.current.add(m.id);
      }
    }
    if (pendingRead.current.size === 0) return;
    clearTimeout(readTimer.current);
    readTimer.current = setTimeout(() => {
      const ids = [...pendingRead.current];
      pendingRead.current.clear();
      unwrap(commands.markRead(ids)).catch(() => ids.forEach((id) => sentRead.current.delete(id)));
    }, 300);
  }, []);
  useEffect(() => {
    scheduleRead();
  }, [data?.messages, scheduleRead]);
  useEffect(() => {
    window.addEventListener("focus", scheduleRead);
    document.addEventListener("visibilitychange", scheduleRead);
    return () => {
      window.removeEventListener("focus", scheduleRead);
      document.removeEventListener("visibilitychange", scheduleRead);
    };
  }, [scheduleRead]);

  const toggleMute = async () => {
    if (!conv) return;
    try {
      await unwrap(commands.setMuted(conversationId, !conv.isMuted));
      setFetched((f) => (f ? { ...f, isMuted: !f.isMuted } : f));
      void reloadConversations();
    } catch {
      /* ignore */
    }
  };
  const toggleImages = async () => {
    if (!conv) return;
    try {
      await unwrap(commands.setAllowRemoteImages(conversationId, !conv.allowRemoteImages));
      setFetched((f) => (f ? { ...f, allowRemoteImages: !f.allowRemoteImages } : f));
      void reloadConversations();
    } catch {
      /* ignore */
    }
  };

  const [menu, setMenu] = useState<{ x: number; y: number; m: MessageView; selection: string } | null>(null);
  const openMenu = useCallback(
    (e: React.MouseEvent, m: MessageView) =>
      setMenu({ x: e.clientX, y: e.clientY, m, selection: window.getSelection()?.toString() ?? "" }),
    [],
  );
  const deleteMessage = async (m: MessageView) => {
    if (await trashMessage(m.id, conversationId)) {
      setData((cur) => (cur ? { ...cur, messages: cur.messages.filter((x) => x.id !== m.id) } : cur));
    }
  };
  const readAll = async () => {
    if (await markConversationRead(conversationId)) {
      setData((cur) => (cur ? { ...cur, messages: cur.messages.map((m) => ({ ...m, isRead: true })) } : cur));
      setFetched((f) => (f ? { ...f, unreadCount: 0 } : f));
    }
  };

  const name = conv?.peerName?.trim() || conv?.peerEmail || "";
  const msgs = data?.messages ?? [];

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-separator px-4">
        {conv && <Avatar name={conv.peerName} email={conv.peerEmail} size={28} />}
        <div className="min-w-0 flex-1">
          <div className="truncate text-[14px] font-semibold leading-tight">{name}</div>
          {conv?.peerName && <div className="truncate text-[12px] leading-tight text-text-sub">{conv.peerEmail}</div>}
        </div>
        {conv && (
          <>
            <label className="flex cursor-pointer items-center gap-1.5 text-[12px] text-text-sub">
              <input type="checkbox" className="accent-[var(--c-accent)]" checked={conv.allowRemoteImages} onChange={toggleImages} />
              画像を常に表示
            </label>
            {conv.unreadCount > 0 && (
              <button
                className="flex h-7 w-7 items-center justify-center rounded-md text-text-sub hover:bg-selected"
                title="すべて既読にする"
                onClick={readAll}
              >
                <CheckAllIcon />
              </button>
            )}
            <button
              className="flex h-7 w-7 items-center justify-center rounded-md text-text-sub hover:bg-selected"
              title={conv.isMuted ? "ミュート解除" : "ミュート"}
              onClick={toggleMute}
            >
              {conv.isMuted ? <BellOffIcon /> : <BellIcon />}
            </button>
            <button
              className="flex h-7 w-7 items-center justify-center rounded-md text-text-sub hover:bg-selected"
              title="会話を削除"
              onClick={() => void trashConversation(conv)}
            >
              <TrashIcon />
            </button>
          </>
        )}
      </div>

      <div className="min-h-0 flex-1">
        {!data ? (
          <div className="flex h-full items-center justify-center"><Spinner /></div>
        ) : msgs.length === 0 ? (
          <div className="flex h-full items-center justify-center text-[13px] text-text-sub">メッセージがありません</div>
        ) : (
          <Virtuoso
            key={data.epoch}
            className="h-full"
            data={msgs}
            firstItemIndex={data.firstIndex}
            initialTopMostItemIndex={data.initial}
            computeItemKey={(_, m) => m.id}
            alignToBottom
            atBottomThreshold={80}
            followOutput={(atBottom) => (atBottom ? "smooth" : false)}
            startReached={loadOlder}
            endReached={() => {
              if (dataRef.current?.hasMoreAfter) void loadAfter();
            }}
            increaseViewportBy={400}
            context={{ loadingOlder, noMore }}
            components={{ Header, Footer }}
            itemContent={(index, m) => {
              const i = index - data.firstIndex;
              return (
                <MessageBubble
                  m={m}
                  prev={msgs[i - 1] ?? null}
                  next={msgs[i + 1] ?? null}
                  peerName={conv?.peerName ?? null}
                  peerEmail={conv?.peerEmail ?? m.fromEmail}
                  highlight={highlightId === m.id}
                  fresh={freshIds.has(m.id)}
                  conversationId={conversationId}
                  onMenu={openMenu}
                />
              );
            }}
          />
        )}
      </div>

      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={[
            ...(menu.selection ? [{ label: "コピー", onClick: () => void navigator.clipboard.writeText(menu.selection) }] : []),
            { label: "このメールを削除…", onClick: () => void deleteMessage(menu.m) },
          ]}
        />
      )}

      <ReplyComposer accountId={accountId} conversationId={conversationId} />
    </div>
  );
}
