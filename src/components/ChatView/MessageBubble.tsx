import { memo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { save } from "@tauri-apps/plugin-dialog";
import type { AttachmentInfo, MessageView } from "../../bindings";
import { commands, unwrap } from "../../lib/api";
import { dayKey, formatDayLabel, formatSize, formatTime, normalizeSubject } from "../../lib/format";
import { Avatar } from "../common/Avatar";
import { DownloadIcon, FileIcon, ImageIcon } from "../common/Icons";
import { HtmlMessage } from "../HtmlMessage/HtmlMessage";

const URL_RE = /(https?:\/\/[^\s<>"'）)」』、。]+)/g;

function Linkified({ text, light }: { text: string; light: boolean }) {
  const parts = text.split(URL_RE);
  return (
    <>
      {parts.map((p, i) => {
        if (i % 2 === 0) return p;
        const m = p.match(/[.,;:!?]+$/);
        const url = m ? p.slice(0, -m[0].length) : p;
        return (
          <span key={i}>
            <a
              href={url}
              className={`cursor-pointer underline ${light ? "text-white" : "text-accent"}`}
              onClick={(e) => {
                e.preventDefault();
                void openUrl(url);
              }}
            >
              {url}
            </a>
            {m ? m[0] : ""}
          </span>
        );
      })}
    </>
  );
}

function attachmentIcon(mime: string | null) {
  return mime?.startsWith("image/") ? <ImageIcon /> : <FileIcon />;
}

function AttachmentChip({ a }: { a: AttachmentInfo }) {
  const [err, setErr] = useState(false);
  const saveAs = async () => {
    try {
      const dest = await save({ defaultPath: a.filename });
      if (dest) await unwrap(commands.saveAttachment(a.id, dest));
    } catch {
      setErr(true);
    }
  };
  return (
    <div
      className="flex max-w-full items-center rounded-lg border border-separator bg-bg-chat text-[13px] text-text"
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        void saveAs();
      }}
    >
      <button
        className="flex min-w-0 items-center gap-2 px-2.5 py-1.5 hover:opacity-70"
        title="開く"
        onClick={() => unwrap(commands.openAttachment(a.id)).catch(() => setErr(true))}
      >
        <span className="shrink-0 text-accent">{attachmentIcon(a.mimeType)}</span>
        <span className="truncate">{a.filename}</span>
        <span className="shrink-0 text-[12px] tabular-nums text-text-sub">{formatSize(a.size)}</span>
      </button>
      <button className="shrink-0 border-l border-separator px-2 py-1.5 text-[12px] text-text-sub hover:text-accent" onClick={saveAs} title="保存…">
        <span className="flex items-center gap-1"><DownloadIcon />保存…</span>
      </button>
      {err && <span className="px-2 text-[12px] text-text-sub">失敗</span>}
    </div>
  );
}

export interface BubbleProps {
  m: MessageView;
  prev: MessageView | null;
  next: MessageView | null;
  peerName: string | null;
  peerEmail: string;
  highlight: boolean;
  /** Fade-in for messages appended after the initial load. */
  fresh: boolean;
  conversationId: number;
  /** Right-click on the message (delete etc.). */
  onMenu: (e: React.MouseEvent, m: MessageView) => void;
}

function sameSender(a: MessageView | null, b: MessageView) {
  return !!a && a.isOutgoing === b.isOutgoing && (a.isOutgoing || a.fromEmail === b.fromEmail);
}

export const MessageBubble = memo(function MessageBubble({ m, prev, next, peerName, peerEmail, highlight, fresh, conversationId, onMenu }: BubbleProps) {
  const [showQuote, setShowQuote] = useState(false);
  const [showHtml, setShowHtml] = useState(false);
  const out = m.isOutgoing;
  const attachPrev = sameSender(prev, m) && dayKey(prev!.date) === dayKey(m.date);
  const attachNext = !!next && sameSender(m, next) && dayKey(next.date) === dayKey(m.date);
  const newDay = !prev || dayKey(prev.date) !== dayKey(m.date);
  const subj = normalizeSubject(m.subject);
  const showSubject = !!subj && (!prev || normalizeSubject(prev.subject) !== subj);

  const R = 18;
  const r = 6;
  const sideTop = attachPrev ? r : R;
  const sideBottom = attachNext ? r : R;
  const radius = out ? `${R}px ${sideTop}px ${sideBottom}px ${R}px` : `${sideTop}px ${R}px ${R}px ${sideBottom}px`;

  const loading = m.bodyState === 0;
  const text = loading ? (m.snippet ?? "") : (m.bodyText ?? "");
  const hasText = text.trim().length > 0;
  const attachments = m.attachments.filter((a) => !(a.contentId && a.mimeType?.startsWith("image/")));
  const showBubble = hasText || (!m.htmlOnly && !m.quotedText) || loading;

  return (
    <div>
      {newDay && (
        <div className="py-3 text-center text-[12px] font-medium text-text-sub">{formatDayLabel(m.date)}</div>
      )}
      {showSubject && (
        <div className="px-12 pb-1 pt-2 text-center text-[12px] font-medium text-text-sub">{subj}</div>
      )}
      <div
        className={`flex items-end gap-2 px-4 ${out ? "flex-row-reverse" : ""} ${fresh ? "anim-bubble-in" : ""}`}
        style={{ paddingTop: attachPrev && !showSubject && !newDay ? 4 : 12 }}
        onContextMenu={(e) => {
          e.preventDefault();
          onMenu(e, m);
        }}
      >
        {!out && (
          <div className="w-7 shrink-0">
            {!attachNext && <Avatar name={peerName} email={peerEmail} size={28} />}
          </div>
        )}
        <div className={`flex min-w-0 flex-col ${out ? "items-end" : "items-start"}`} style={{ maxWidth: showHtml ? "92%" : "65%" }}>
          {showBubble && (
            <div
              className={`selectable max-w-full whitespace-pre-wrap break-words px-[14px] py-2 text-[14px] leading-[1.45] ${out ? "bg-bubble-me text-white" : "bg-bubble-them text-text"} ${loading ? "opacity-60" : ""} ${highlight ? "ring-2 ring-accent ring-offset-2 ring-offset-bg-chat" : ""}`}
              style={{ borderRadius: radius, transition: "box-shadow 200ms" }}
            >
              {hasText ? <Linkified text={text} light={out} /> : <span className="opacity-70">（本文なし）</span>}
              {!loading && m.quotedText && (
                <div>
                  <button
                    className={`mt-1 rounded px-1.5 text-[12px] ${out ? "bg-white/20" : "bg-black/10 dark:bg-white/10"}`}
                    onClick={() => setShowQuote((v) => !v)}
                    title={showQuote ? "引用を隠す" : "引用を表示"}
                  >
                    {showQuote ? "引用を隠す" : "…"}
                  </button>
                  {showQuote && (
                    <div className="mt-1 border-l-2 border-current/40 pl-2 text-[13px] opacity-80">
                      <Linkified text={m.quotedText} light={out} />
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
          {m.hasHtml && (
            <>
              <button
                className={
                  m.htmlOnly
                    ? "mt-1 rounded-lg bg-button px-3 py-1.5 text-[13px] font-medium text-white"
                    : "mt-1 text-[12px] text-accent hover:underline"
                }
                onClick={() => setShowHtml((v) => !v)}
              >
                {showHtml ? "HTML を閉じる" : "HTML で表示"}
              </button>
              {showHtml && <HtmlMessage messageId={m.id} conversationId={conversationId} />}
            </>
          )}
          {attachments.length > 0 && (
            <div className={`mt-1 flex max-w-full flex-col gap-1 ${out ? "items-end" : "items-start"}`}>
              {attachments.map((a) => (
                <AttachmentChip key={a.id} a={a} />
              ))}
            </div>
          )}
        </div>
        <span className="mb-1 shrink-0 text-[12px] tabular-nums text-text-sub">{formatTime(m.date)}</span>
      </div>
    </div>
  );
});
