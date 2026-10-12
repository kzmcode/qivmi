import { useEffect, useRef, useState } from "react";
import { commands, unwrap } from "../../lib/api";
import { reloadAccounts } from "../../lib/conversations";
import { useApp } from "../../stores/app";
import { CheckIcon, ChevronDownIcon } from "../common/Icons";

/** Runs the interactive login; exposes a waiting flag and an error message. */
export function useAddAccount() {
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    if (waiting) return;
    setWaiting(true);
    setError(null);
    try {
      const acc = await unwrap(commands.addAccount());
      await reloadAccounts();
      useApp.getState().setCurrentAccount(acc.id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setWaiting(false);
    }
  };
  return { waiting, error, run };
}

export function AccountSwitcher() {
  const accounts = useApp((s) => s.accounts);
  const currentId = useApp((s) => s.currentAccountId);
  const setCurrent = useApp((s) => s.setCurrentAccount);
  const [open, setOpen] = useState(false);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const add = useAddAccount();
  const ref = useRef<HTMLDivElement>(null);
  const current = accounts.find((a) => a.id === currentId);

  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", down);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key);
    };
  }, [open]);

  const remove = async (id: string) => {
    setConfirmId(null);
    try {
      await unwrap(commands.removeAccount(id));
    } catch {
      /* surfaced by next reload */
    }
    await reloadAccounts();
  };

  return (
    <div ref={ref} className="relative min-w-0 flex-1">
      <button
        className="flex h-7 w-full items-center gap-1 rounded-md px-2 text-[13px] font-medium hover:bg-black/5 dark:hover:bg-white/10"
        onClick={() => setOpen((v) => !v)}
        title={current?.email}
      >
        <span className="truncate">{add.waiting ? "ログイン待機中…" : (current?.email ?? "アカウント")}</span>
        <ChevronDownIcon />
      </button>
      {open && (
        <div className="absolute left-0 top-8 z-30 w-72 rounded-lg border border-separator bg-bg-chat py-1 shadow-lg">
          {accounts.map((a) => (
            <div key={a.id} className="px-1">
              <div className="flex items-center gap-1 rounded-md hover:bg-selected">
                <button
                  className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-left text-[13px]"
                  onClick={() => {
                    if (a.id !== currentId) setCurrent(a.id);
                    setOpen(false);
                  }}
                >
                  <span className="w-4 shrink-0 text-accent">{a.id === currentId && <CheckIcon />}</span>
                  <span className="truncate">{a.email}</span>
                  {a.needsReauth && <span className="shrink-0 text-[11px] text-text-sub">要再ログイン</span>}
                </button>
                {confirmId === a.id ? (
                  <span className="flex shrink-0 gap-1 pr-1 text-[12px]">
                    <button className="font-medium text-accent" onClick={() => remove(a.id)}>削除する</button>
                    <button className="text-text-sub" onClick={() => setConfirmId(null)}>戻る</button>
                  </span>
                ) : (
                  <button className="shrink-0 px-2 text-[12px] text-text-sub hover:text-accent" onClick={() => setConfirmId(a.id)}>
                    削除
                  </button>
                )}
              </div>
              {confirmId === a.id && (
                <p className="px-2 pb-1 text-[11px] text-text-sub">ログアウトし、このアカウントのローカルデータを削除します。</p>
              )}
            </div>
          ))}
          <div className="my-1 border-t border-separator" />
          <button
            className="block w-full px-3 py-1.5 text-left text-[13px] hover:bg-selected disabled:opacity-60"
            disabled={add.waiting}
            onClick={() => {
              setOpen(false);
              void add.run();
            }}
          >
            アカウントを追加
          </button>
        </div>
      )}
      {add.waiting && (
        <div className="absolute left-0 top-8 z-30 w-64 rounded-lg border border-separator bg-bg-chat px-3 py-2 text-[12px] shadow-lg">
          ブラウザでログインしてください…
        </div>
      )}
      {add.error && !add.waiting && (
        <div className="absolute left-0 top-8 z-30 w-64 rounded-lg border border-separator bg-bg-chat px-3 py-2 text-[12px] text-text-sub shadow-lg">
          {add.error}
        </div>
      )}
    </div>
  );
}
