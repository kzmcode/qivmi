import { useCallback, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands, unwrap } from "../../lib/api";
import type { SetupStatus } from "../../lib/api";
import { useFileDrop } from "../Composer/useFileDrop";

export interface OnboardingProps { status: SetupStatus; onDone: () => void }

// Qivmi's GitHub Pages site (homepage + privacy policy), required to publish the consent screen.
const PAGES_URL = "https://kzmcode.github.io/qivmi";
const PAGES_DOMAIN = "kzmcode.github.io";
const CONSOLE = "https://console.cloud.google.com";
const STEP_TITLES = [
  "はじめに",
  "プロジェクト作成",
  "Gmail API 有効化",
  "同意画面の設定",
  "本番環境に公開",
  "クライアント ID 作成",
  "認証情報の取り込み",
  "Gmail にログイン",
];
const LAST = STEP_TITLES.length - 1;

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function Kbd({ children }: { children: ReactNode }) {
  return <code className="rounded bg-selected px-1.5 py-0.5 text-[12px]">{children}</code>;
}

function Row({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="flex gap-3 border-b border-separator py-2 text-[13px] last:border-b-0">
      <div className="w-32 shrink-0 text-text-sub">{k}</div>
      <div className="min-w-0 flex-1">{v}</div>
    </div>
  );
}

function PrimaryBtn(props: { onClick: () => void; children: ReactNode; disabled?: boolean }) {
  return (
    <button
      type="button"
      disabled={props.disabled}
      onClick={props.onClick}
      className="rounded-full bg-button px-5 py-2 text-[13px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-50"
    >
      {props.children}
    </button>
  );
}

function SecondaryBtn(props: { onClick: () => void; children: ReactNode; disabled?: boolean }) {
  return (
    <button
      type="button"
      disabled={props.disabled}
      onClick={props.onClick}
      className="rounded-full border border-separator px-5 py-2 text-[13px] transition-colors hover:bg-selected disabled:opacity-50"
    >
      {props.children}
    </button>
  );
}

export function Onboarding({ status, onDone }: OnboardingProps) {
  const [step, setStep] = useState(status.client ? LAST : 0);
  const [projectId, setProjectId] = useState(status.client?.projectId ?? "");
  const [importedPath, setImportedPath] = useState<string | null>(null);
  const [imported, setImported] = useState(!!status.client);
  const [importing, setImporting] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  const [deleted, setDeleted] = useState<"yes" | "no" | null>(null);
  const [dragOver, setDragOver] = useState(false);
  const [loggingIn, setLoggingIn] = useState(false);
  const [loginError, setLoginError] = useState<string | null>(null);

  const withProject = (url: string) => {
    const p = projectId.trim();
    return p ? `${url}${url.includes("?") ? "&" : "?"}project=${encodeURIComponent(p)}` : url;
  };
  const go = (url: string) => {
    openUrl(url).catch(() => {});
  };

  const doImport = useCallback(async (path: string) => {
    setImporting(true);
    setImportError(null);
    try {
      await unwrap(commands.importClientCredentials(path));
      setImported(true);
      setImportedPath(path);
      setDeleted(null);
    } catch (e) {
      setImportError(errMsg(e));
    } finally {
      setImporting(false);
    }
  }, []);

  useFileDrop(
    (paths) => {
      const p = paths.find((x) => x.toLowerCase().endsWith(".json")) ?? paths[0];
      if (p) void doImport(p);
    },
    setDragOver,
    step === 6 && !imported,
  );

  async function pickJson() {
    try {
      const r = await open({ filters: [{ name: "JSON", extensions: ["json"] }] });
      if (typeof r === "string") await doImport(r);
    } catch (e) {
      setImportError(errMsg(e));
    }
  }

  async function removeJson() {
    if (!importedPath) return;
    try {
      await unwrap(commands.deleteFile(importedPath));
      setDeleted("yes");
    } catch (e) {
      setImportError(`削除できませんでした: ${errMsg(e)}`);
    }
  }

  async function login() {
    setLoggingIn(true);
    setLoginError(null);
    try {
      await unwrap(commands.addAccount());
      onDone();
    } catch (e) {
      setLoginError(errMsg(e));
      setLoggingIn(false);
    }
  }

  const consoleBtn = (label: string, url: string) => (
    <PrimaryBtn onClick={() => go(url)}>{label}</PrimaryBtn>
  );

  let body: ReactNode;
  switch (step) {
    case 0:
      body = (
        <>
          <p>
            Qivmi は Gmail をチャット形式で読める軽量ビューアーです。Google へのログインには OAuth クライアントが必要で、
            <b>利用者ひとりひとりが自分の無料 Google Cloud プロジェクトで作成</b>します（BYO クライアント方式）。
          </p>
          <ul className="mt-3 list-disc space-y-1 pl-5 text-text-sub">
            <li>すべて無料です。請求先アカウント（クレジットカード）の登録は不要です。</li>
            <li>作成した認証情報は、この Mac のキーチェーンにだけ保存されます。</li>
            <li>所要時間の目安は 5〜10 分です。</li>
          </ul>
          <p className="mt-4 text-[13px] text-text-sub">
            ターミナルが得意な方は <Kbd>qivmi setup</Kbd> コマンドでも同じ設定ができます。
            {status.gcloudAvailable && (
              <> <Kbd>gcloud</Kbd> が見つかったので、<Kbd>qivmi setup</Kbd> ならプロジェクト作成（手順 2）と Gmail API 有効化（手順 3）を自動で実行できます。</>
            )}
          </p>
        </>
      );
      break;
    case 1:
      body = (
        <>
          <p>Google Cloud Console で新しいプロジェクトを作成します。名前は自由です（例: qivmi-あなたの名前）。</p>
          <div className="mt-4">{consoleBtn("Console を開く", `${CONSOLE}/projectcreate`)}</div>
          <label className="mt-5 block text-[13px]">
            <span className="text-text-sub">プロジェクト ID（任意。次以降のリンクでこのプロジェクトを自動選択します）</span>
            <input
              value={projectId}
              onChange={(e) => setProjectId(e.target.value)}
              placeholder="qivmi-123456"
              className="mt-1 w-full rounded-lg border border-separator bg-transparent px-3 py-2 outline-none focus:border-accent"
            />
          </label>
        </>
      );
      break;
    case 2:
      body = (
        <>
          <p>作成したプロジェクトで「Gmail API」を有効にします。ページが開いたら「有効にする」を押してください。</p>
          <div className="mt-4">{consoleBtn("Console を開く", withProject(`${CONSOLE}/apis/library/gmail.googleapis.com`))}</div>
        </>
      );
      break;
    case 3:
      body = (
        <>
          <p>「Google Auth Platform」で同意画面を設定します。次の値を入力してください。</p>
          <div className="mt-3 rounded-xl border border-separator px-4">
            <Row k="アプリ名" v={<Kbd>Qivmi</Kbd>} />
            <Row k="ユーザーの種類" v="外部" />
            <Row k="サポートメール" v="自分の Gmail アドレス" />
            <Row k="デベロッパーの連絡先" v="自分の Gmail アドレス" />
            <Row k="アプリのホームページ" v={<Kbd>{`${PAGES_URL}/`}</Kbd>} />
            <Row k="プライバシー ポリシー" v={<Kbd>{`${PAGES_URL}/privacy`}</Kbd>} />
            <Row k="承認済みドメイン" v={<Kbd>{PAGES_DOMAIN}</Kbd>} />
          </div>
          <p className="mt-2 text-[13px] text-text-sub">ホームページとプライバシー ポリシーがないと「本番環境」に公開できません。ロゴは設定しないでください（Google の確認が必要になります）。</p>
          <div className="mt-3 flex flex-wrap gap-2">{consoleBtn("同意画面を開く", withProject(`${CONSOLE}/auth/branding`))}</div>
          <p className="mt-5">続けて「データアクセス」でスコープを追加します。</p>
          <div className="mt-3 rounded-xl border border-separator px-4">
            <Row k="スコープ" v={<span className="space-x-1"><Kbd>gmail.modify</Kbd><Kbd>openid</Kbd><Kbd>email</Kbd></span>} />
          </div>
          <div className="mt-3">
            <SecondaryBtn onClick={() => go(withProject(`${CONSOLE}/auth/scopes`))}>スコープ設定を開く</SecondaryBtn>
          </div>
        </>
      );
      break;
    case 4:
      body = (
        <>
          <div className="rounded-xl border-2 border-amber-500 bg-amber-500/10 p-4">
            <div className="text-[15px] font-semibold text-amber-700 dark:text-amber-400">必須: 公開ステータスを「本番環境」にしてください</div>
            <p className="mt-2">
              「対象」ページで <b>「アプリを公開」</b> を押します。<b>審査の申請は不要</b>です。
              これを省くと「テスト」状態のままになり、<b>7 日ごとにログインが失効</b>します。
            </p>
          </div>
          <div className="mt-4">{consoleBtn("対象ページを開く", withProject(`${CONSOLE}/auth/audience`))}</div>
          <div className="mt-5 rounded-xl bg-selected p-4 text-[13px]">
            <div className="mb-1 font-semibold">初回ログイン時に出る警告について</div>
            <p>
              「Google はこのアプリを確認していません」と表示されます。自分で作ったプロジェクトなので問題ありません。
              「<b>詳細</b>」→「<b>Qivmi（安全ではないページ）に移動</b>」を選んで進んでください。
            </p>
          </div>
        </>
      );
      break;
    case 5:
      body = (
        <>
          <p>OAuth クライアント ID を作成し、JSON をダウンロードします。</p>
          <ol className="mt-3 list-decimal space-y-1 pl-5">
            <li>アプリケーションの種類で「<b>デスクトップ アプリ</b>」を選ぶ</li>
            <li>名前は任意（例: qivmi）で「作成」</li>
            <li>表示されたダイアログの「<b>JSON をダウンロード</b>」を押す</li>
          </ol>
          <div className="mt-4">{consoleBtn("Console を開く", withProject(`${CONSOLE}/auth/clients/create`))}</div>
        </>
      );
      break;
    case 6:
      body = imported ? (
        <div>
          <div className="rounded-xl bg-selected p-4 text-[14px]">認証情報を取り込みました。</div>
          {importedPath && deleted === null && (
            <div className="mt-4">
              <p>ダウンロードした JSON を削除しますか？</p>
              <p className="mt-1 break-all text-[12px] text-text-sub">{importedPath}</p>
              <div className="mt-3 flex gap-2">
                <PrimaryBtn onClick={() => void removeJson()}>削除する</PrimaryBtn>
                <SecondaryBtn onClick={() => setDeleted("no")}>残す</SecondaryBtn>
              </div>
            </div>
          )}
          {deleted === "yes" && <p className="mt-3 text-text-sub">ファイルを削除しました。</p>}
        </div>
      ) : (
        <>
          <p>ダウンロードした <Kbd>client_secret_….json</Kbd> を取り込みます。</p>
          <div
            className={`mt-4 flex h-40 flex-col items-center justify-center rounded-2xl border-2 border-dashed text-center transition-colors ${
              dragOver ? "border-accent bg-selected" : "border-separator"
            }`}
          >
            <div className="text-[14px]">{importing ? "取り込み中…" : "ここにファイルをドラッグ＆ドロップ"}</div>
            <div className="mt-1 text-[12px] text-text-sub">または</div>
            <div className="mt-2">
              <SecondaryBtn onClick={() => void pickJson()} disabled={importing}>ファイルを選択</SecondaryBtn>
            </div>
          </div>
        </>
      );
      break;
    default:
      body = (
        <>
          <p>最後に Gmail アカウントでログインします。ボタンを押すとブラウザが開きます。</p>
          <div className="mt-4">
            <PrimaryBtn onClick={() => void login()} disabled={loggingIn}>
              {loggingIn ? "ログイン待機中…" : "Gmail にログイン"}
            </PrimaryBtn>
          </div>
          {loggingIn && <p className="mt-3 text-text-sub">ブラウザでログインしてください…</p>}
          {loginError && (
            <div className="mt-3 rounded-lg bg-red-500/10 p-3 text-[13px] text-red-600 dark:text-red-400">
              <div>{loginError}</div>
              <div className="mt-1 text-text-sub">
                ログインが繰り返し失敗する場合、同意画面が「テスト」のままの可能性があります（手順 5 を確認してください）。
              </div>
            </div>
          )}
        </>
      );
  }

  const canNext = step === 6 ? imported : true;

  return (
    <div className="flex h-full w-full items-center justify-center bg-gradient-to-b from-bg-sidebar to-bg-chat p-6">
      <div className="flex max-h-full w-[640px] max-w-full flex-col overflow-hidden rounded-3xl border border-separator bg-bg-chat shadow-xl">
        <div className="flex items-center justify-between px-8 pt-7">
          <div>
            <div className="text-[12px] text-text-sub">
              ステップ {step + 1} / {STEP_TITLES.length}
            </div>
            <h1 className="mt-0.5 text-[22px] font-semibold tracking-tight">{STEP_TITLES[step]}</h1>
          </div>
          <div className="flex gap-1.5" aria-hidden>
            {STEP_TITLES.map((_, i) => (
              <span key={i} className={`h-2 w-2 rounded-full ${i === step ? "bg-accent" : i < step ? "bg-glacier" : "bg-separator"}`} />
            ))}
          </div>
        </div>
        <div className="selectable flex-1 overflow-y-auto px-8 py-5 text-[14px] leading-relaxed">
          {importError && step === 6 && (
            <div className="mb-3 rounded-lg bg-red-500/10 p-3 text-[13px] text-red-600 dark:text-red-400">{importError}</div>
          )}
          {body}
        </div>
        <div className="flex items-center justify-between border-t border-separator px-8 py-4">
          <SecondaryBtn onClick={() => setStep((s) => Math.max(0, s - 1))} disabled={step === 0 || loggingIn}>
            戻る
          </SecondaryBtn>
          {step < LAST && (
            <PrimaryBtn onClick={() => setStep((s) => Math.min(LAST, s + 1))} disabled={!canNext}>
              次へ
            </PrimaryBtn>
          )}
        </div>
      </div>
    </div>
  );
}
