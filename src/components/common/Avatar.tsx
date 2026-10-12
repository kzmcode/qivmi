const SIZES = { 40: "text-[17px]", 28: "text-[12px]" } as const;

function hash(s: string) {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0;
  return Math.abs(h);
}

export function initialOf(name: string | null | undefined, email: string): string {
  const src = name?.trim() || email.trim() || "?";
  return (Array.from(src)[0] ?? "?").toUpperCase();
}

export function Avatar({ name, email, size = 40 }: { name?: string | null; email: string; size?: 40 | 28 }) {
  const c = (hash(email.toLowerCase()) % 3) + 1;
  return (
    <div
      aria-hidden
      className={`shrink-0 rounded-full flex items-center justify-center text-white font-semibold ${SIZES[size]}`}
      style={{ width: size, height: size, background: `var(--c-avatar-${c})` }}
    >
      {initialOf(name, email)}
    </div>
  );
}
