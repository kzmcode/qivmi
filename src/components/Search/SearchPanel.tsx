import { useEffect, useRef, useState, type ReactNode } from "react";
import { commands, unwrap } from "../../lib/api";
import type { SearchHit } from "../../lib/api";
import { useApp } from "../../stores/app";

export interface SearchPanelProps { accountId: string; onClose: () => void }

const DAY = 86_400_000;

function parseDate(s: string): number | null {
  if (!s) return null;
  const [y, m, d] = s.split("-").map(Number);
  if (!y || !m || !d) return null;
  return new Date(y, m - 1, d).getTime();
}

function fmtDate(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()}`;
}

function highlight(text: string, q: string): ReactNode {
  const needle = q.trim();
  if (!needle) return text;
  const lower = text.toLowerCase();
  const n = needle.toLowerCase();
  const out: ReactNode[] = [];
  let i = 0;
  let k = 0;
  while (i < text.length) {
    const j = lower.indexOf(n, i);
    if (j < 0) break;
    if (j > i) out.push(text.slice(i, j));
    out.push(
      <mark key={k++} className="rounded-sm bg-glacier/60 px-0.5 text-inherit">
        {text.slice(j, j + n.length)}
      </mark>,
    );
    i = j + n.length;
  }
  out.push(text.slice(i));
  return out;
}

export function SearchPanel({ accountId, onClose }: SearchPanelProps) {
  const [text, setText] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [searched, setSearched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const seq = useRef(0);

  const hasQuery = text.trim() !== "" || from !== "" || to !== "";

  useEffect(() => {
    if (!hasQuery) {
      seq.current++;
      setHits([]);
      setSearched(false);
      setLoading(false);
      setError(null);
      return;
    }
    const my = ++seq.current;
    setLoading(true);
    const t = setTimeout(async () => {
      try {
        const dTo = parseDate(to);
        const res = await unwrap(
          commands.searchMessages({
            accountId,
            text: text.trim() || null,
            dateFrom: parseDate(from),
            dateTo: dTo == null ? null : dTo + DAY,
            limit: 100,
          }),
        );
        if (my !== seq.current) return;
        setHits(res);
        setSel(0);
        setError(null);
        setSearched(true);
      } catch (e) {
        if (my !== seq.current) return;
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (my === seq.current) setLoading(false);
      }
    }, 150);
    return () => clearTimeout(t);
  }, [accountId, text, from, to, hasQuery]);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-idx="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  function choose(h: SearchHit) {
    useApp.getState().selectConversation(h.conversationId, h.messageId);
    onClose();
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setSel((s) => Math.min(s + 1, hits.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSel((s) => Math.max(s - 1, 0));
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      const h = hits[sel];
      if (h) {
        e.preventDefault();
        choose(h);
      }
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/30 pt-[10vh]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={onKeyDown}
    >
      <div
        role="dialog"
        aria-label="検索"
        className="flex max-h-[75vh] w-[640px] max-w-[94vw] flex-col overflow-hidden rounded-2xl bg-bg-chat shadow-2xl"
      >
        <div className="border-b border-separator px-4 pb-3 pt-4">
          <input
            autoFocus
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="メッセージを検索"
            className="w-full bg-transparent text-[17px] outline-none placeholder:text-text-sub"
          />
          <div className="mt-3 flex items-center gap-2 text-[12px] text-text-sub">
            <label className="flex items-center gap-1.5">
              開始日
              <input
                type="date"
                value={from}
                max={to || undefined}
                onChange={(e) => setFrom(e.target.value)}
                className="rounded-md border border-separator bg-transparent px-1.5 py-0.5 text-text"
              />
            </label>
            <span>〜</span>
            <label className="flex items-center gap-1.5">
              終了日
              <input
                type="date"
                value={to}
                min={from || undefined}
                onChange={(e) => setTo(e.target.value)}
                className="rounded-md border border-separator bg-transparent px-1.5 py-0.5 text-text"
              />
            </label>
            {(from || to) && (
              <button
                type="button"
                onClick={() => {
                  setFrom("");
                  setTo("");
                }}
                className="text-accent hover:underline"
              >
                期間をクリア
              </button>
            )}
            <span className="ml-auto">{loading ? "検索中…" : searched ? `${hits.length} 件` : ""}</span>
          </div>
        </div>

        <div ref={listRef} className="min-h-[96px] flex-1 overflow-y-auto">
          {error ? (
            <div className="p-6 text-center text-[13px] text-red-600 dark:text-red-400">検索に失敗しました: {error}</div>
          ) : !hasQuery ? (
            <div className="p-6 text-center text-[13px] text-text-sub">
              キーワードや期間を入力して検索します（オフラインでも使えます）
            </div>
          ) : searched && hits.length === 0 && !loading ? (
            <div className="p-6 text-center text-[13px] text-text-sub">一致するメッセージはありません</div>
          ) : (
            hits.map((h, i) => (
              <button
                type="button"
                key={h.messageId}
                data-idx={i}
                onMouseMove={() => setSel(i)}
                onClick={() => choose(h)}
                className={`block w-full border-b border-separator px-4 py-2.5 text-left ${i === sel ? "bg-selected" : ""}`}
              >
                <div className="flex items-baseline gap-2">
                  <span className="truncate text-[13px] font-semibold">{h.peerName || h.peerEmail}</span>
                  {h.peerName && <span className="truncate text-[11px] text-text-sub">{h.peerEmail}</span>}
                  <span className="tabular-nums ml-auto shrink-0 text-[11px] text-text-sub">
                    {h.isOutgoing ? "送信 · " : ""}
                    {fmtDate(h.date)}
                  </span>
                </div>
                {h.subject && <div className="truncate text-[12px]">{highlight(h.subject, text)}</div>}
                <div className="line-clamp-2 text-[12px] text-text-sub">{highlight(h.excerpt, text)}</div>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
