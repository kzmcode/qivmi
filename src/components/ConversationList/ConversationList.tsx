import { memo, useEffect, useState } from "react";
import { Virtuoso } from "react-virtuoso";
import type { ConversationSummary } from "../../bindings";
import { commands, unwrap } from "../../lib/api";
import { markConversationRead, trashConversation } from "../../lib/actions";
import { reloadConversations } from "../../lib/conversations";
import { formatListDate } from "../../lib/format";
import { useApp } from "../../stores/app";
import { useAddAccount } from "../AccountSwitcher/AccountSwitcher";
import { Avatar } from "../common/Avatar";
import { ContextMenu } from "../common/ContextMenu";
import { BellOffIcon } from "../common/Icons";

const Row = memo(function Row({
  c,
  selected,
  onSelect,
  onMenu,
}: {
  c: ConversationSummary;
  selected: boolean;
  onSelect: (id: number) => void;
  onMenu: (e: React.MouseEvent, c: ConversationSummary) => void;
}) {
  const name = c.peerName?.trim() || c.peerEmail;
  return (
    <div className="h-16 px-2 py-0.5">
      <button
        className={`flex h-full w-full items-center gap-3 rounded-lg px-2 text-left ${selected ? "bg-selected" : "hover:bg-black/5 dark:hover:bg-white/5"}`}
        onClick={() => onSelect(c.id)}
        onContextMenu={(e) => {
          e.preventDefault();
          onMenu(e, c);
        }}
      >
        <Avatar name={c.peerName} email={c.peerEmail} size={40} />
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            <span className="min-w-0 flex-1 truncate text-[15px] font-semibold">{name}</span>
            <span className="shrink-0 text-[12px] tabular-nums text-text-sub">{formatListDate(c.lastMessageAt)}</span>
          </div>
          <div className="mt-0.5 flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate text-[13px] text-text-sub">{c.lastSnippet ?? ""}</span>
            {c.isMuted && (
              <span className="shrink-0 text-text-sub" title="ミュート中">
                <BellOffIcon size={13} />
              </span>
            )}
            {c.unreadCount > 0 && (
              <span
                className={`flex h-[18px] min-w-[18px] shrink-0 items-center justify-center rounded-full px-1.5 text-[11px] font-semibold tabular-nums text-white ${c.isMuted ? "bg-text-sub" : "bg-unread-badge"}`}
              >
                {c.unreadCount > 999 ? "999+" : c.unreadCount}
              </span>
            )}
          </div>
        </div>
      </button>
    </div>
  );
});

export function ConversationList() {
  const accountId = useApp((s) => s.currentAccountId);
  const accounts = useApp((s) => s.accounts);
  const conversations = useApp((s) => s.conversations);
  const selectedId = useApp((s) => s.selectedConversationId);
  const filter = useApp((s) => s.listFilter);
  const setFilter = useApp((s) => s.setListFilter);
  const sync = useApp((s) => (s.currentAccountId ? s.syncStatus[s.currentAccountId] : undefined));
  const [menu, setMenu] = useState<{ x: number; y: number; c: ConversationSummary } | null>(null);
  const add = useAddAccount();
  const needsReauth = accounts.some((a) => a.needsReauth);

  useEffect(() => {
    const t = setTimeout(() => void reloadConversations(), filter ? 80 : 0);
    return () => clearTimeout(t);
  }, [accountId, filter]);

  const select = (id: number) => useApp.getState().selectConversation(id);
  const openMenu = (e: React.MouseEvent, c: ConversationSummary) => setMenu({ x: e.clientX, y: e.clientY, c });

  const syncing = sync && (sync.phase === "listing" || sync.phase === "metadata");
  const pct = sync && sync.total > 0 ? Math.min(100, (sync.fetched / sync.total) * 100) : 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="px-3 pb-2">
        <input
          className="h-8 w-full rounded-lg bg-black/5 px-3 text-[14px] outline-none placeholder:text-text-sub focus:ring-2 focus:ring-accent/40 dark:bg-white/10"
          placeholder="検索"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      </div>

      {needsReauth && (
        <div className="mx-3 mb-2 rounded-lg border border-separator bg-bg-chat/70 p-3 text-[12px]">
          <div className="text-[13px] font-semibold">再ログインが必要です</div>
          <button
            className="mt-2 rounded-md bg-button px-3 py-1 text-[13px] font-medium text-white disabled:opacity-60"
            disabled={add.waiting}
            onClick={() => void add.run()}
          >
            {add.waiting ? "ブラウザでログインしてください…" : "ログインする"}
          </button>
          {add.error && <p className="mt-1 text-text-sub">{add.error}</p>}
          <p className="mt-2 leading-relaxed text-text-sub">
            ログイン後 7 日前後で毎回切れる場合は、OAuth 同意画面が『テスト』のままの可能性があります。Cloud Console で『本番環境』に公開してください。
          </p>
        </div>
      )}

      {syncing && sync && (
        <div className="mx-3 mb-2">
          <div className="mb-1 text-[12px] tabular-nums text-text-sub">
            {sync.phase === "metadata" && sync.total > 0
              ? `1 年分のメールを取得中 ${sync.fetched.toLocaleString()} / ${sync.total.toLocaleString()}`
              : "メールを一覧しています…"}
          </div>
          <div className="h-1 overflow-hidden rounded-full bg-separator">
            <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${pct}%` }} />
          </div>
        </div>
      )}
      {sync?.phase === "error" && (
        <div className="mx-3 mb-2 text-[12px] text-text-sub">同期エラー: {sync.message ?? "不明なエラー"}</div>
      )}

      <div className="min-h-0 flex-1">
        {conversations.length === 0 ? (
          <div className="px-4 pt-6 text-center text-[13px] text-text-sub">
            {filter ? "一致する相手がいません" : syncing ? "" : "会話がありません"}
          </div>
        ) : (
          <Virtuoso
            data={conversations}
            computeItemKey={(_, c) => c.id}
            fixedItemHeight={64}
            itemContent={(_, c) => <Row c={c} selected={c.id === selectedId} onSelect={select} onMenu={openMenu} />}
          />
        )}
      </div>

      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          items={[
            ...(menu.c.unreadCount > 0
              ? [{ label: "すべて既読にする", onClick: () => void markConversationRead(menu.c.id) }]
              : []),
            {
              label: menu.c.isMuted ? "ミュート解除" : "ミュート",
              onClick: () => {
                void unwrap(commands.setMuted(menu.c.id, !menu.c.isMuted)).then(reloadConversations, () => {});
              },
            },
            { label: "会話を削除…", onClick: () => void trashConversation(menu.c) },
          ]}
        />
      )}
    </div>
  );
}
