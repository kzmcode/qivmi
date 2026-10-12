// Formatting helpers shared by the list and chat views.
const pad = (n: number) => String(n).padStart(2, "0");

export function formatTime(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function sameDay(a: Date, b: Date) {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/** List date: today → HH:mm, this year → M月D日, else YYYY/M/D. */
export function formatListDate(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  if (sameDay(d, now)) return formatTime(ms);
  if (d.getFullYear() === now.getFullYear()) return `${d.getMonth() + 1}月${d.getDate()}日`;
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()}`;
}

export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

const WEEK = ["日", "月", "火", "水", "木", "金", "土"];

export function formatDayLabel(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  if (sameDay(d, now)) return "今日";
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (sameDay(d, y)) return "昨日";
  const base = `${d.getMonth() + 1}月${d.getDate()}日(${WEEK[d.getDay()]})`;
  return d.getFullYear() === now.getFullYear() ? base : `${d.getFullYear()}年${base}`;
}

export function formatSize(n: number | null): string {
  if (n == null) return "";
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/** Subject without Re:/Fwd: prefixes, for detecting subject changes. */
export function normalizeSubject(s: string | null): string {
  if (!s) return "";
  return s.replace(/^\s*((re|fwd?|fw|返信|転送)\s*[:：]\s*)+/i, "").trim();
}
