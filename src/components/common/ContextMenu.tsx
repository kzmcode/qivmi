import { useEffect } from "react";

export interface MenuItem { label: string; onClick: () => void }

/** Minimal custom context menu positioned at (x, y); closes on any outside click / Esc. */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const left = Math.min(x, window.innerWidth - 180);
  const top = Math.min(y, window.innerHeight - items.length * 32 - 16);
  return (
    <div className="fixed inset-0 z-50" onMouseDown={onClose} onContextMenu={(e) => { e.preventDefault(); onClose(); }}>
      <div
        className="absolute min-w-40 rounded-lg border border-separator bg-bg-chat py-1 shadow-lg"
        style={{ left, top }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        {items.map((it) => (
          <button
            key={it.label}
            className="block w-full px-3 py-1.5 text-left text-[13px] hover:bg-selected"
            onClick={() => { it.onClick(); onClose(); }}
          >
            {it.label}
          </button>
        ))}
      </div>
    </div>
  );
}
