// Tiptap-based composer (lazy chunk). Used by ReplyComposer and NewMessageComposer.
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { EditorContent, useEditor, useEditorState } from "@tiptap/react";
import type { Editor as TiptapEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import Image from "@tiptap/extension-image";
import Placeholder from "@tiptap/extension-placeholder";
import { open } from "@tauri-apps/plugin-dialog";
import { commands, events, unwrap } from "../../lib/api";
import type { InlineImage, OutgoingAttachment } from "../../lib/api";
import { useFileDrop } from "./useFileDrop";
import "./composer.css";

const MAX_TOTAL = 25 * 1024 * 1024;

export interface EditorProps {
  mode: "reply" | "new";
  accountId: string;
  conversationId?: number;
  onClose?: () => void;
}

interface Att { path: string; name: string; size: number }
type Phase = "undo" | "sending" | "queued" | "failed";
interface Toast { pendingId: string | null; phase: Phase; message: string }
interface Snapshot { json: unknown; attachments: Att[] }

const EMAIL_RE = /^[^\s@,;]+@[^\s@,;]+\.[^\s@,;]+$/;

function splitAddrs(s: string): string[] {
  return s.split(/[,，、;；\s]+/).map((x) => x.trim()).filter(Boolean);
}

function fmtSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function baseName(p: string): string {
  return p.split(/[\\/]/).pop() ?? p;
}

function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}

/** Replace embedded data: images with cid: references and collect their bytes. */
function extractInline(html: string): { html: string; inline: InlineImage[]; bytes: number } {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const inline: InlineImage[] = [];
  let bytes = 0;
  doc.querySelectorAll("img").forEach((img) => {
    const m = /^data:([^;,]+);base64,(.*)$/s.exec(img.getAttribute("src") ?? "");
    if (!m) return;
    const contentId = `img-${crypto.randomUUID()}`;
    inline.push({ contentId, mimeType: m[1], dataBase64: m[2] });
    bytes += Math.floor((m[2].length * 3) / 4);
    img.setAttribute("src", `cid:${contentId}`);
    img.removeAttribute("alt");
  });
  return { html: doc.body.innerHTML, inline, bytes };
}

function inlineBytesOf(html: string): number {
  let bytes = 0;
  for (const m of html.matchAll(/src="data:[^;,"]+;base64,([^"]*)"/g)) bytes += Math.floor((m[1].length * 3) / 4);
  return bytes;
}

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

const iconCls = "h-4 w-4";
const Icons = {
  link: (
    <svg className={iconCls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-1 1M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l1-1" />
    </svg>
  ),
  list: (
    <svg className={iconCls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <path d="M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01" />
    </svg>
  ),
  image: (
    <svg className={iconCls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="9" cy="10" r="1.5" />
      <path d="M21 16l-5-5-8 8" />
    </svg>
  ),
  clip: (
    <svg className={iconCls} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M21 11l-9 9a5 5 0 0 1-7-7l9-9a3.5 3.5 0 0 1 5 5l-9 9a2 2 0 0 1-3-3l8-8" />
    </svg>
  ),
};

function TBtn(props: { active?: boolean; title: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={props.title}
      aria-label={props.title}
      onMouseDown={(e) => e.preventDefault()}
      onClick={props.onClick}
      className={`flex h-7 w-7 items-center justify-center rounded-md text-sm transition-colors hover:bg-selected ${
        props.active ? "bg-selected text-accent" : "text-text-sub"
      }`}
    >
      {props.children}
    </button>
  );
}

export default function Editor({ mode, accountId, conversationId, onClose }: EditorProps) {
  const isReply = mode === "reply";
  const [focused, setFocused] = useState(false);
  const [picking, setPicking] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [attachments, setAttachments] = useState<Att[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const [busy, setBusy] = useState(false);
  const [linkOpen, setLinkOpen] = useState(false);
  const [linkUrl, setLinkUrl] = useState("");
  const [to, setTo] = useState("");
  const [cc, setCc] = useState("");
  const [subject, setSubject] = useState("");

  const toastRef = useRef<Toast | null>(null);
  toastRef.current = toast;
  const snapRef = useRef<Snapshot | null>(null);
  const attRef = useRef<Att[]>([]);
  attRef.current = attachments;
  const convRef = useRef(conversationId);
  convRef.current = conversationId;
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const sendRef = useRef<() => void>(() => {});
  const editorRef = useRef<TiptapEditor | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const insertImages = useCallback(async (files: File[]) => {
    const ed = editorRef.current;
    if (!ed) return;
    for (const f of files) {
      const used = attRef.current.reduce((s, a) => s + a.size, 0) + inlineBytesOf(ed.getHTML());
      if (used + f.size > MAX_TOTAL) {
        setError("添付ファイルの合計サイズが 25MB を超えています");
        return;
      }
      try {
        const src = await readAsDataUrl(f);
        ed.chain().focus().setImage({ src, alt: f.name }).run();
      } catch (e) {
        setError(`画像を読み込めませんでした: ${errMsg(e)}`);
      }
    }
  }, []);

  const scheduleSave = useCallback((ed: TiptapEditor) => {
    if (!isReply) return;
    if (saveTimer.current) clearTimeout(saveTimer.current);
    const id = convRef.current;
    if (id == null) return;
    saveTimer.current = setTimeout(() => {
      saveTimer.current = null;
      if (ed.isDestroyed) return;
      if (ed.isEmpty) void commands.deleteDraft(id);
      else void commands.saveDraft(id, JSON.stringify(ed.getJSON()));
    }, 800);
  }, [isReply]);

  const editor = useEditor({
    extensions: [
      StarterKit.configure({
        link: { openOnClick: false, autolink: true, HTMLAttributes: { rel: "noopener noreferrer" } },
        heading: false,
        blockquote: false,
        codeBlock: false,
        horizontalRule: false,
      }),
      Image.configure({ allowBase64: true }),
      Placeholder.configure({ placeholder: "メッセージを入力" }),
    ],
    autofocus: !isReply,
    editorProps: {
      handleKeyDown: (_v, e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
          e.preventDefault();
          sendRef.current();
          return true;
        }
        return false;
      },
      handlePaste: (_v, e) => {
        const files = Array.from(e.clipboardData?.files ?? []).filter((f) => f.type.startsWith("image/"));
        if (files.length === 0) return false;
        e.preventDefault();
        void insertImages(files);
        return true;
      },
      handleDrop: (_v, e) => {
        const files = Array.from((e as DragEvent).dataTransfer?.files ?? []).filter((f) => f.type.startsWith("image/"));
        if (files.length === 0) return false;
        e.preventDefault();
        void insertImages(files);
        return true;
      },
    },
    onUpdate: ({ editor: ed }) => scheduleSave(ed),
  });
  editorRef.current = editor;

  const state = useEditorState({
    editor,
    selector: (ctx) => ({
      bold: ctx.editor?.isActive("bold") ?? false,
      italic: ctx.editor?.isActive("italic") ?? false,
      link: ctx.editor?.isActive("link") ?? false,
      list: ctx.editor?.isActive("bulletList") ?? false,
    }),
  });

  // Drafts: restore on conversation change, flush pending save on switch/unmount.
  useEffect(() => {
    if (!isReply || !editor || conversationId == null) return;
    let cancelled = false;
    const id = conversationId;
    setAttachments([]);
    setError(null);
    commands.getDraft(id).then((r) => {
      if (cancelled || r.status !== "ok" || !r.data || editor.isDestroyed) return;
      if (!editor.isEmpty) return;
      try {
        editor.commands.setContent(JSON.parse(r.data.contentJson), { emitUpdate: false });
      } catch {
        /* corrupt draft: ignore */
      }
    });
    return () => {
      cancelled = true;
      if (saveTimer.current) {
        clearTimeout(saveTimer.current);
        saveTimer.current = null;
        if (!editor.isDestroyed) {
          if (editor.isEmpty) void commands.deleteDraft(id);
          else void commands.saveDraft(id, JSON.stringify(editor.getJSON()));
        }
      }
      if (!editor.isDestroyed) editor.commands.clearContent(false);
    };
  }, [isReply, editor, conversationId]);

  // Send status events
  useEffect(() => {
    let un: (() => void) | undefined;
    let dead = false;
    events.sendStatusEvent
      .listen((ev) => {
        const t = toastRef.current;
        if (!t || t.pendingId !== ev.payload.pendingId) return;
        switch (ev.payload.state) {
          case "sending":
            setToast({ ...t, phase: "sending", message: "送信中…" });
            break;
          case "sent":
            setToast(null);
            if (!isReply) onClose?.();
            break;
          case "cancelled":
            setToast(null);
            break;
          case "queued":
            setToast({ ...t, phase: "queued", message: "オフラインのため送信待ち。オンライン復帰時に送信します" });
            if (!isReply) closeTimer.current = setTimeout(() => onClose?.(), 3000);
            else setTimeout(() => setToast((c) => (c?.pendingId === t.pendingId ? null : c)), 8000);
            break;
          case "failed":
            restore();
            setToast({ pendingId: null, phase: "failed", message: `送信に失敗しました${ev.payload.message ? `: ${ev.payload.message}` : ""}` });
            break;
          default:
            break;
        }
      })
      .then((u) => {
        if (dead) u();
        else un = u;
      });
    return () => {
      dead = true;
      un?.();
      if (closeTimer.current) clearTimeout(closeTimer.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isReply, onClose]);

  // Auto-dismiss failure toast
  useEffect(() => {
    if (toast?.phase !== "failed") return;
    const t = setTimeout(() => setToast(null), 10000);
    return () => clearTimeout(t);
  }, [toast]);

  function restore() {
    const ed = editorRef.current;
    const snap = snapRef.current;
    if (!ed || !snap || ed.isDestroyed) return;
    ed.commands.setContent(snap.json as never, { emitUpdate: true });
    setAttachments(snap.attachments);
  }

  const addPaths = useCallback(async (paths: string[]) => {
    const fresh = paths.filter((p) => !attRef.current.some((a) => a.path === p));
    if (fresh.length === 0) return;
    try {
      const sizes = await unwrap(commands.fileSizes(fresh));
      const added: Att[] = fresh.map((p, i) => ({ path: p, name: baseName(p), size: sizes[i] ?? 0 }));
      const inl = editorRef.current ? inlineBytesOf(editorRef.current.getHTML()) : 0;
      const total = attRef.current.reduce((s, a) => s + a.size, 0) + added.reduce((s, a) => s + a.size, 0) + inl;
      if (total > MAX_TOTAL) {
        setError("添付ファイルの合計サイズが 25MB を超えています");
        return;
      }
      setError(null);
      setAttachments((cur) => [...cur, ...added]);
    } catch (e) {
      setError(`ファイルを追加できませんでした: ${errMsg(e)}`);
    }
  }, []);

  useFileDrop((paths) => void addPaths(paths), setDragOver);

  async function pickFiles() {
    setPicking(true);
    try {
      const r = await open({ multiple: true });
      if (r) await addPaths(Array.isArray(r) ? r : [r]);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setPicking(false);
    }
  }

  function applyLink() {
    if (!editor) return;
    let url = linkUrl.trim();
    if (url === "") editor.chain().focus().extendMarkRange("link").unsetLink().run();
    else {
      if (!/^[a-z][a-z0-9+.-]*:/i.test(url)) url = `https://${url}`;
      editor.chain().focus().extendMarkRange("link").setLink({ href: url }).run();
    }
    setLinkOpen(false);
    setLinkUrl("");
  }

  async function send() {
    const ed = editorRef.current;
    if (!ed || busy || toast?.phase === "undo") return;
    const atts = attRef.current;
    if (ed.isEmpty && atts.length === 0) return;
    setError(null);
    setBusy(true);
    try {
      let toAddrs: string[];
      let ccAddrs: string[] = [];
      let subj: string;
      if (isReply) {
        const ctx = await unwrap(commands.getReplyContext(conversationId!));
        toAddrs = ctx.to;
        subj = ctx.subject;
      } else {
        toAddrs = splitAddrs(to);
        ccAddrs = splitAddrs(cc);
        if (toAddrs.length === 0) throw new Error("宛先を入力してください");
        const bad = [...toAddrs, ...ccAddrs].find((a) => !EMAIL_RE.test(a));
        if (bad) throw new Error(`メールアドレスが正しくありません: ${bad}`);
        subj = subject.trim();
      }
      const { html, inline, bytes } = extractInline(ed.getHTML());
      if (atts.reduce((s, a) => s + a.size, 0) + bytes > MAX_TOTAL) {
        throw new Error("添付ファイルの合計サイズが 25MB を超えています");
      }
      const snapshot: Snapshot = { json: ed.getJSON(), attachments: atts };
      const attachmentsReq: OutgoingAttachment[] = atts.map((a) => ({ path: a.path }));
      const ticket = await unwrap(
        commands.sendMessage({
          accountId,
          conversationId: isReply ? conversationId! : null,
          to: toAddrs,
          cc: ccAddrs,
          subject: subj,
          html,
          text: ed.getText({ blockSeparator: "\n" }),
          attachments: attachmentsReq,
          inlineImages: inline,
        }),
      );
      snapRef.current = snapshot;
      if (saveTimer.current) {
        clearTimeout(saveTimer.current);
        saveTimer.current = null;
      }
      ed.commands.clearContent(false);
      setAttachments([]);
      if (isReply && conversationId != null) void commands.deleteDraft(conversationId);
      setToast({ pendingId: ticket.pendingId, phase: "undo", message: "送信しました" });
      const pid = ticket.pendingId;
      setTimeout(() => {
        setToast((c) => (c && c.pendingId === pid && c.phase === "undo" ? { ...c, phase: "sending", message: "送信中…" } : c));
      }, ticket.undoWindowMs);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  }
  sendRef.current = () => void send();

  async function undo() {
    const t = toastRef.current;
    if (!t?.pendingId) return;
    try {
      const ok = await unwrap(commands.cancelSend(t.pendingId));
      if (ok) {
        restore();
        setToast(null);
      } else {
        setToast({ ...t, phase: "sending", message: "送信中…" });
      }
    } catch (e) {
      setError(errMsg(e));
    }
  }

  const toastEl = toast && (
    <div
      role="status"
      className={`flex items-center gap-3 rounded-full px-4 py-1.5 text-[13px] shadow-lg ${
        toast.phase === "failed" ? "bg-red-600 text-white" : "bg-text text-bg-chat"
      }`}
    >
      <span>{toast.message}</span>
      {toast.phase === "undo" && (
        <>
          <span className="opacity-60">·</span>
          <button type="button" onClick={() => void undo()} className="font-semibold underline-offset-2 hover:underline">
            取り消す
          </button>
        </>
      )}
    </div>
  );

  const showToolbar = focused || picking || !isReply || linkOpen;

  const toolbar = (
    <div className={`flex items-center gap-0.5 ${showToolbar ? "" : "hidden"}`}>
      <TBtn title="太字" active={state?.bold} onClick={() => editor?.chain().focus().toggleBold().run()}>
        <span className="font-bold">B</span>
      </TBtn>
      <TBtn title="斜体" active={state?.italic} onClick={() => editor?.chain().focus().toggleItalic().run()}>
        <span className="italic">I</span>
      </TBtn>
      <TBtn
        title="リンク"
        active={state?.link || linkOpen}
        onClick={() => {
          setLinkUrl((editor?.getAttributes("link").href as string | undefined) ?? "");
          setLinkOpen((v) => !v);
        }}
      >
        {Icons.link}
      </TBtn>
      <TBtn title="箇条書き" active={state?.list} onClick={() => editor?.chain().focus().toggleBulletList().run()}>
        {Icons.list}
      </TBtn>
      <TBtn title="画像を挿入" onClick={() => fileInput.current?.click()}>
        {Icons.image}
      </TBtn>
      <TBtn title="ファイルを添付" onClick={() => void pickFiles()}>
        {Icons.clip}
      </TBtn>
      <input
        ref={fileInput}
        type="file"
        accept="image/*"
        multiple
        className="hidden"
        onChange={(e) => {
          const files = Array.from(e.target.files ?? []);
          e.target.value = "";
          if (files.length) void insertImages(files);
        }}
      />
    </div>
  );

  const linkRow = linkOpen && (
    <div className="flex items-center gap-2 pb-1">
      <input
        autoFocus
        value={linkUrl}
        onChange={(e) => setLinkUrl(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            applyLink();
          } else if (e.key === "Escape") {
            setLinkOpen(false);
            editor?.commands.focus();
          }
        }}
        placeholder="https://example.com"
        className="min-w-0 flex-1 rounded-md border border-separator bg-transparent px-2 py-1 text-[13px] outline-none focus:border-accent"
      />
      <button type="button" onClick={applyLink} className="rounded-md bg-button px-2.5 py-1 text-[13px] text-white">
        適用
      </button>
    </div>
  );

  const chips = attachments.length > 0 && (
    <div className="flex flex-wrap gap-1.5 pb-1.5">
      {attachments.map((a) => (
        <span key={a.path} className="flex max-w-[260px] items-center gap-1.5 rounded-full bg-selected px-2.5 py-1 text-[12px]">
          <span className="truncate">{a.name}</span>
          <span className="shrink-0 text-text-sub">{fmtSize(a.size)}</span>
          <button
            type="button"
            aria-label={`${a.name} を削除`}
            onClick={() => setAttachments((cur) => cur.filter((x) => x.path !== a.path))}
            className="shrink-0 text-text-sub hover:text-text"
          >
            ×
          </button>
        </span>
      ))}
    </div>
  );

  const errEl = error && <div className="pb-1 text-[12px] text-red-600 dark:text-red-400">{error}</div>;

  const sendBtn = (
    <button
      type="button"
      onClick={() => void send()}
      disabled={busy}
      className="rounded-full bg-button px-4 py-1.5 text-[13px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-50"
    >
      送信
    </button>
  );

  if (isReply) {
    return (
      <div
        className="relative border-t border-separator bg-bg-chat px-3 py-2"
        onFocusCapture={() => setFocused(true)}
        onBlurCapture={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocused(false);
        }}
      >
        {toastEl && <div className="pointer-events-none absolute bottom-full left-0 right-0 flex justify-center pb-2"><div className="pointer-events-auto">{toastEl}</div></div>}
        {chips}
        {errEl}
        {linkRow}
        <div
          className={`qivmi-editor flex items-end gap-2 rounded-2xl border bg-bg-chat px-3 py-2 ${
            dragOver ? "border-accent ring-2 ring-accent/40" : "border-separator"
          }`}
        >
          <div className="min-h-[32px] max-h-[240px] min-w-0 flex-1 cursor-text self-center overflow-y-auto" onClick={() => editor?.commands.focus()}>
            <EditorContent editor={editor} />
          </div>
          {sendBtn}
        </div>
        <div className={showToolbar ? "pt-1" : ""}>{toolbar}</div>
      </div>
    );
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/30"
      onKeyDown={(e) => {
        if (e.key === "Escape" && !linkOpen) onClose?.();
      }}
    >
      <div
        role="dialog"
        aria-label="新規メッセージ"
        className={`flex max-h-[85vh] w-[640px] max-w-[94vw] flex-col rounded-2xl bg-bg-chat shadow-2xl ${
          dragOver ? "ring-2 ring-accent" : ""
        }`}
      >
        <div className="flex items-center justify-between border-b border-separator px-4 py-3">
          <div className="text-[15px] font-semibold">新規メッセージ</div>
          <button type="button" aria-label="閉じる" onClick={onClose} className="text-lg leading-none text-text-sub hover:text-text">
            ×
          </button>
        </div>
        <div className="border-b border-separator px-4 text-[14px]">
          {[
            { label: "宛先", v: to, set: setTo, ph: "alice@example.com, bob@example.com", focus: true },
            { label: "Cc", v: cc, set: setCc, ph: "任意" },
            { label: "件名", v: subject, set: setSubject, ph: "" },
          ].map((f) => (
            <label key={f.label} className="flex items-center gap-3 border-b border-separator py-2 last:border-b-0">
              <span className="w-10 shrink-0 text-text-sub">{f.label}</span>
              <input
                value={f.v}
                onChange={(e) => f.set(e.target.value)}
                placeholder={f.ph}
                autoFocus={f.focus}
                className="min-w-0 flex-1 bg-transparent outline-none"
              />
            </label>
          ))}
        </div>
        <div className="qivmi-editor min-h-[200px] flex-1 cursor-text overflow-y-auto px-4 py-3" onClick={() => editor?.commands.focus()}>
          <EditorContent editor={editor} />
        </div>
        <div className="px-4 pt-1">
          {chips}
          {errEl}
          {linkRow}
        </div>
        <div className="flex items-center justify-between gap-3 px-3 pb-3 pt-1">
          {toolbar}
          <div className="flex items-center gap-3">
            {toastEl}
            <span className="text-[11px] text-text-sub">⌘Enter で送信</span>
            {sendBtn}
          </div>
        </div>
      </div>
    </div>
  );
}
