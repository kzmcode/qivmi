import type { ReactNode } from "react";

/** Backdrop + sheet container for overlay panels. */
export function Modal({ onClose, children, width = 640, top = false }: { onClose: () => void; children: ReactNode; width?: number; top?: boolean }) {
  return (
    <div
      className={`fixed inset-0 z-40 flex justify-center bg-black/30 anim-crossfade ${top ? "items-start pt-[12vh]" : "items-center"}`}
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        className="max-h-[78vh] overflow-auto rounded-2xl border border-separator bg-bg-chat shadow-2xl"
        style={{ width: `min(${width}px, calc(100vw - 32px))` }}
        role="dialog"
      >
        {children}
      </div>
    </div>
  );
}
