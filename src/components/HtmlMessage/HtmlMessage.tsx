import { useCallback, useEffect, useState } from "react";
import type { HtmlContent } from "../../bindings";
import { commands, unwrap } from "../../lib/api";

/** Sandboxed HTML mail view. No scripts, no same-origin: height can't be measured, so it is fixed. */
export function HtmlMessage({ messageId, conversationId }: { messageId: number; conversationId: number }) {
  const [content, setContent] = useState<HtmlContent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tall, setTall] = useState(false);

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
        title="HTML メール"
        sandbox="allow-popups allow-popups-to-escape-sandbox"
        srcDoc={content.html}
        className="w-full rounded-lg border border-separator bg-white"
        style={{ height: tall ? 900 : 480 }}
      />
      <button className="mt-1 text-[12px] text-accent hover:underline" onClick={() => setTall((v) => !v)}>
        {tall ? "縮小" : "全体を表示"}
      </button>
    </div>
  );
}
