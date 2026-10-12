// Light wrapper: Tiptap lives in the lazily loaded ./Editor chunk (requirements §4.2).
import { Suspense, lazy, useEffect, useState } from "react";

const Editor = lazy(() => import("./Editor"));

export interface ReplyComposerProps { accountId: string; conversationId: number }

function Placeholder({ onActivate }: { onActivate: () => void }) {
  return (
    <div className="border-t border-separator bg-bg-chat px-3 py-2">
      <div
        tabIndex={0}
        onFocus={onActivate}
        onMouseDown={onActivate}
        className="min-h-[48px] cursor-text rounded-xl border border-separator px-3 py-3 text-text-sub"
      >
        メッセージを入力
      </div>
    </div>
  );
}

export function ReplyComposer(props: ReplyComposerProps) {
  const [load, setLoad] = useState(false);
  useEffect(() => {
    const w = window as unknown as {
      requestIdleCallback?: (cb: () => void, o?: { timeout: number }) => number;
      cancelIdleCallback?: (h: number) => void;
    };
    if (w.requestIdleCallback) {
      const h = w.requestIdleCallback(() => setLoad(true), { timeout: 2000 });
      return () => w.cancelIdleCallback?.(h);
    }
    const t = setTimeout(() => setLoad(true), 500);
    return () => clearTimeout(t);
  }, []);
  const fallback = <Placeholder onActivate={() => setLoad(true)} />;
  if (!load) return fallback;
  return (
    <Suspense fallback={fallback}>
      <Editor mode="reply" accountId={props.accountId} conversationId={props.conversationId} />
    </Suspense>
  );
}
