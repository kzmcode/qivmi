import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { commands, unwrap } from "../../lib/api";
import type { ClientInfo, Settings } from "../../lib/api";
import { useApp } from "../../stores/app";

export interface SettingsPanelProps { onClose: () => void }

const CATEGORIES: { key: string; label: string }[] = [
  { key: "promotions", label: "プロモーション" },
  { key: "social", label: "ソーシャル" },
  { key: "updates", label: "新着" },
  { key: "forums", label: "フォーラム" },
];

const DEFAULTS: Settings = {
  hiddenCategories: ["promotions", "social", "updates", "forums"],
  notificationsEnabled: true,
  useContactPhotos: false,
  pubsubEnabled: false,
  pubsubSubscription: null,
  pubsubTopic: null,
  sidebarWidth: 300,
};

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function maskClientId(id: string): string {
  const suffix = ".apps.googleusercontent.com";
  const head = id.endsWith(suffix) ? id.slice(0, -suffix.length) : id;
  return `${head.slice(0, 4)}…${id.endsWith(suffix) ? suffix : ""}`;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-6">
      <h2 className="mb-2 text-[12px] font-semibold text-text-sub">{title}</h2>
      <div className="rounded-xl border border-separator px-4 py-1">{children}</div>
    </section>
  );
}

function Line({ children }: { children: ReactNode }) {
  return <div className="flex items-center justify-between gap-3 border-b border-separator py-2.5 last:border-b-0">{children}</div>;
}

function Check(props: { label: ReactNode; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <label className={`flex cursor-pointer items-center gap-2.5 ${props.disabled ? "opacity-50" : ""}`}>
      <input
        type="checkbox"
        checked={props.checked}
        disabled={props.disabled}
        onChange={(e) => props.onChange(e.target.checked)}
        className="h-4 w-4 accent-[var(--c-accent)]"
      />
      <span>{props.label}</span>
    </label>
  );
}

export function SettingsPanel({ onClose }: SettingsPanelProps) {
  const stored = useApp((s) => s.settings);
  const accounts = useApp((s) => s.accounts);
  const [draft, setDraft] = useState<Settings>(stored ?? DEFAULTS);
  const [client, setClient] = useState<ClientInfo | null>(null);
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [busyAcc, setBusyAcc] = useState(false);

  useEffect(() => {
    if (!stored) {
      commands.getSettings().then((r) => {
        if (r.status === "ok") setDraft(r.data);
      });
    }
    commands.getSetupStatus().then((r) => {
      if (r.status === "ok") setClient(r.data.client);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const patch = (p: Partial<Settings>) => setDraft((d) => ({ ...d, ...p }));
  const dirty = JSON.stringify(draft) !== JSON.stringify(stored);

  async function save() {
    setSaving(true);
    setMsg(null);
    try {
      const s: Settings = {
        ...draft,
        pubsubTopic: draft.pubsubEnabled ? draft.pubsubTopic?.trim() || null : draft.pubsubTopic,
        pubsubSubscription: draft.pubsubEnabled ? draft.pubsubSubscription?.trim() || null : draft.pubsubSubscription,
      };
      if (s.pubsubEnabled && (!s.pubsubTopic || !s.pubsubSubscription)) {
        throw new Error("Pub/Sub を有効にするには Topic と Subscription を入力してください");
      }
      await unwrap(commands.updateSettings(s));
      useApp.getState().setSettings(s);
      setDraft(s);
      setMsg({ kind: "ok", text: "保存しました" });
    } catch (e) {
      setMsg({ kind: "err", text: errMsg(e) });
    } finally {
      setSaving(false);
    }
  }

  async function relogin() {
    setBusyAcc(true);
    setMsg(null);
    try {
      await unwrap(commands.addAccount());
      useApp.getState().setAccounts(await unwrap(commands.listAccounts()));
    } catch (e) {
      setMsg({ kind: "err", text: `ログインに失敗しました: ${errMsg(e)}` });
    } finally {
      setBusyAcc(false);
    }
  }

  async function replaceClient() {
    try {
      const r = await open({ filters: [{ name: "JSON", extensions: ["json"] }] });
      if (typeof r !== "string") return;
      setClient(await unwrap(commands.importClientCredentials(r)));
      setMsg({ kind: "ok", text: "OAuth クライアントを差し替えました。アカウントの再ログインが必要な場合があります" });
    } catch (e) {
      setMsg({ kind: "err", text: errMsg(e) });
    }
  }

  async function removeClient() {
    try {
      await unwrap(commands.removeClientCredentials());
      setClient(null);
      setConfirmRemove(false);
      setMsg({ kind: "ok", text: "OAuth クライアントを削除しました" });
    } catch (e) {
      setMsg({ kind: "err", text: errMsg(e) });
    }
  }

  const btn = "rounded-full border border-separator px-3 py-1 text-[12px] transition-colors hover:bg-selected disabled:opacity-50";
  const input = "w-full rounded-lg border border-separator bg-transparent px-2.5 py-1.5 text-[13px] outline-none focus:border-accent disabled:opacity-50";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/30"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") onClose();
      }}
    >
      <div role="dialog" aria-label="設定" className="flex max-h-[88vh] w-[560px] max-w-[94vw] flex-col rounded-2xl bg-bg-chat shadow-2xl">
        <div className="flex items-center justify-between border-b border-separator px-5 py-3.5">
          <h1 className="text-[16px] font-semibold">設定</h1>
          <button type="button" aria-label="閉じる" onClick={onClose} className="text-lg leading-none text-text-sub hover:text-text">
            ×
          </button>
        </div>

        <div className="flex-1 overflow-y-auto px-5 pb-2 pt-4 text-[13px]">
          <Section title="一覧に表示するカテゴリ">
            {CATEGORIES.map((c) => (
              <Line key={c.key}>
                <Check
                  label={c.label}
                  checked={!draft.hiddenCategories.includes(c.key)}
                  onChange={(show) =>
                    patch({
                      hiddenCategories: show
                        ? draft.hiddenCategories.filter((k) => k !== c.key)
                        : [...draft.hiddenCategories, c.key],
                    })
                  }
                />
              </Line>
            ))}
            <div className="pb-2 text-[11px] text-text-sub">チェックを外したカテゴリのメールは相手一覧に表示されません。</div>
          </Section>

          <Section title="通知">
            <Line>
              <Check label="新着メールを通知する" checked={draft.notificationsEnabled} onChange={(v) => patch({ notificationsEnabled: v })} />
            </Line>
          </Section>

          <Section title="アカウント">
            {accounts.length === 0 && <div className="py-2.5 text-text-sub">アカウントがありません</div>}
            {accounts.map((a) => (
              <Line key={a.id}>
                <div className="min-w-0">
                  <div className="truncate">{a.displayName || a.email}</div>
                  {a.displayName && <div className="truncate text-[11px] text-text-sub">{a.email}</div>}
                  {a.needsReauth && <div className="text-[11px] text-red-600 dark:text-red-400">再ログインが必要です</div>}
                </div>
                {a.needsReauth && (
                  <button type="button" className={btn} disabled={busyAcc} onClick={() => void relogin()}>
                    {busyAcc ? "ログイン待機中…" : "再ログイン"}
                  </button>
                )}
              </Line>
            ))}
          </Section>

          <Section title="OAuth クライアント">
            {client ? (
              <>
                <Line>
                  <span className="text-text-sub">クライアント ID</span>
                  <span className="selectable truncate">{maskClientId(client.clientId)}</span>
                </Line>
                <Line>
                  <span className="text-text-sub">プロジェクト ID</span>
                  <span className="selectable truncate">{client.projectId ?? "—"}</span>
                </Line>
                <Line>
                  {confirmRemove ? (
                    <>
                      <span className="text-[12px]">クライアントを削除するとログインできなくなります。削除しますか？</span>
                      <span className="flex shrink-0 gap-2">
                        <button type="button" className={btn} onClick={() => setConfirmRemove(false)}>キャンセル</button>
                        <button type="button" className="rounded-full bg-red-600 px-3 py-1 text-[12px] text-white" onClick={() => void removeClient()}>削除</button>
                      </span>
                    </>
                  ) : (
                    <>
                      <span className="text-[11px] text-text-sub">認証情報はキーチェーンに保存されています</span>
                      <span className="flex shrink-0 gap-2">
                        <button type="button" className={btn} onClick={() => void replaceClient()}>差し替え</button>
                        <button type="button" className={btn} onClick={() => setConfirmRemove(true)}>削除</button>
                      </span>
                    </>
                  )}
                </Line>
              </>
            ) : (
              <Line>
                <span className="text-text-sub">クライアントは登録されていません</span>
                <button type="button" className={btn} onClick={() => void replaceClient()}>JSON を選択</button>
              </Line>
            )}
          </Section>

          <Section title="詳細設定">
            <div className="py-2.5">
              <Check label="Pub/Sub でリアルタイムに新着を受け取る" checked={draft.pubsubEnabled} onChange={(v) => patch({ pubsubEnabled: v })} />
              <div className="mt-1 pl-6 text-[11px] text-text-sub">
                自分の GCP プロジェクトで Pub/Sub API の有効化、Topic と pull 型 Subscription の作成、
                gmail-api-push@system.gserviceaccount.com への発行権限付与が必要です。pubsub スコープを使うため、有効化後はアカウントの再ログインが必要です。
              </div>
              <div className="mt-2 space-y-2 pl-6">
                <input
                  className={input}
                  disabled={!draft.pubsubEnabled}
                  placeholder="projects/<project>/topics/<topic>"
                  value={draft.pubsubTopic ?? ""}
                  onChange={(e) => patch({ pubsubTopic: e.target.value })}
                />
                <input
                  className={input}
                  disabled={!draft.pubsubEnabled}
                  placeholder="projects/<project>/subscriptions/<subscription>"
                  value={draft.pubsubSubscription ?? ""}
                  onChange={(e) => patch({ pubsubSubscription: e.target.value })}
                />
              </div>
            </div>
            <Line>
              <Check
                label={<>連絡先の写真を使う <span className="text-text-sub">（未対応・将来の機能）</span></>}
                checked={draft.useContactPhotos}
                disabled
                onChange={(v) => patch({ useContactPhotos: v })}
              />
            </Line>
          </Section>
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-separator px-5 py-3">
          <div className={`min-w-0 truncate text-[12px] ${msg?.kind === "err" ? "text-red-600 dark:text-red-400" : "text-text-sub"}`}>
            {msg?.text}
          </div>
          <div className="flex shrink-0 gap-2">
            <button type="button" className={btn} onClick={onClose}>閉じる</button>
            <button
              type="button"
              disabled={saving || !dirty}
              onClick={() => void save()}
              className="rounded-full bg-button px-4 py-1 text-[12px] font-medium text-white disabled:opacity-50"
            >
              保存
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
