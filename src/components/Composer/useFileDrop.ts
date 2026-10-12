// Window-level file drop (Tauri delivers dropped files as paths, not DOM events).
// Several consumers can be mounted at once (reply box + new-message sheet); only the most
// recently mounted one receives drops.
import { useEffect, useRef } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

type Handler = (paths: string[]) => void;
type OverHandler = (over: boolean) => void;
interface Entry { drop: Handler; over?: OverHandler }

const stack: Entry[] = [];
let unlisten: (() => void) | null = null;
let starting = false;

function ensureListener() {
  if (unlisten || starting) return;
  starting = true;
  getCurrentWebview()
    .onDragDropEvent((ev) => {
      const top = stack[stack.length - 1];
      if (!top) return;
      const p = ev.payload;
      if (p.type === "enter" || p.type === "over") top.over?.(true);
      else if (p.type === "leave") top.over?.(false);
      else if (p.type === "drop") {
        top.over?.(false);
        if (p.paths.length > 0) top.drop(p.paths);
      }
    })
    .then((u) => {
      starting = false;
      if (stack.length === 0) u();
      else unlisten = u;
    })
    .catch(() => {
      starting = false;
    });
}

export function useFileDrop(onDrop: Handler, onOver?: OverHandler, enabled = true) {
  const dropRef = useRef(onDrop);
  const overRef = useRef(onOver);
  dropRef.current = onDrop;
  overRef.current = onOver;
  useEffect(() => {
    if (!enabled) return;
    const entry: Entry = { drop: (p) => dropRef.current(p), over: (o) => overRef.current?.(o) };
    stack.push(entry);
    ensureListener();
    return () => {
      const i = stack.indexOf(entry);
      if (i >= 0) stack.splice(i, 1);
      if (stack.length === 0 && unlisten) {
        unlisten();
        unlisten = null;
      }
    };
  }, [enabled]);
}
