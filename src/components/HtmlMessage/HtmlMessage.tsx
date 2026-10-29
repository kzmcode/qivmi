import { useCallback, useEffect, useRef, useState } from "react";
import type { HtmlContent } from "../../bindings";
import { commands, unwrap } from "../../lib/api";

/**
 * Sandboxed HTML mail view. Scripts never run (no `allow-scripts`, sanitized HTML, CSP
 * `default-src 'none'` inside). `allow-same-origin` only lets this component read the rendered
 * height so the frame grows to fit the mail instead of scrolling inside a fixed box.
 */
export function HtmlMessage({ messageId, conversationId }: { messageId: number; conversationId: number }) {
  const [content, setContent] = useState<HtmlContent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [height, setHeight] = useState(200);
  const frame = useRef<HTMLIFrameElement>(null);
  const observer = useRef<ResizeObserver | null>(null);

  const load = useCallback(async () => {
    try {
      setContent(await unwrap(commands.getMessageHtml(messageId)));
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [messageId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => () => observer.current?.disconnect(), []);

  // Fit the frame to its document (again when images load or the width changes).
  const fit = () => {
    const doc = frame.current?.contentDocument;
    if (!doc?.documentElement) return;
    const measure = () => setHeight(Math.max(60, Math.ceil(doc.documentElement.scrollHeight)));
    measure();
    observer.current?.disconnect();
    observer.current = new ResizeObserver(measure);
    observer.current.observe(doc.documentElement);
    if (doc.body) observer.current.observe(doc.body);
  };

  const allowImages = async () => {
    try {
      await unwrap(commands.setAllowRemoteImages(conversationId, true));
    } catch {
      return;
    }
    await load();
  };

  if (error) return <div className="mt-2 text-[12px] text-text-sub">HTML を読み込めませんでした: {error}</div>;
  if (!content) return <div className="mt-2 text-[12px] text-text-sub">読み込み中…</div>;

  return (
    <div className="mt-2 w-full">
      {content.blockedRemote > 0 && (
        <div className="mb-1 flex flex-wrap items-center gap-2 text-[12px] text-text-sub">
          <span>外部画像をブロックしました（{content.blockedRemote}件）</span>
          <button className="font-medium text-accent hover:underline" onClick={allowImages}>
            この相手の画像を常に表示
          </button>
        </div>
      )}
      <iframe
        ref={frame}
        title="HTML メール"
        sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
        srcDoc={content.html}
        onLoad={fit}
        scrolling="no"
        className="w-full rounded-lg border border-separator bg-white"
        style={{ height }}
      />
    </div>
  );
}
