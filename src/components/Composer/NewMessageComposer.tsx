// Light wrapper: Tiptap lives in the lazily loaded ./Editor chunk (requirements §4.2).
import { Suspense, lazy } from "react";

const Editor = lazy(() => import("./Editor"));

export interface NewMessageComposerProps { accountId: string; onClose: () => void }

export function NewMessageComposer(props: NewMessageComposerProps) {
  return (
    <Suspense
      fallback={
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/30">
          <div className="rounded-xl bg-bg-chat px-6 py-4 text-text-sub shadow-xl">読み込み中…</div>
        </div>
      }
    >
      <Editor mode="new" accountId={props.accountId} onClose={props.onClose} />
    </Suspense>
  );
}
