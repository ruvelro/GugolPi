// Estado del run clásico en curso, alimentado por los eventos del backend.

import { on } from "./api";
import type { ClassicFinished, ClassicRun, ClassicStarted, ClassicTrace } from "./types";

export interface ClassicState {
  active: boolean;
  current?: ClassicStarted;
  trace: string[];
  result?: ClassicRun;
  error?: string;
  cancelled: boolean;
}

type Listener = (state: ClassicState) => void;

const state: ClassicState = { active: false, trace: [], cancelled: false };
const listeners = new Set<Listener>();

function notify() {
  listeners.forEach((l) => l(state));
}

export function subscribeClassic(listener: Listener): () => void {
  listeners.add(listener);
  listener(state);
  return () => listeners.delete(listener);
}

export function classicState(): ClassicState {
  return state;
}

let wired = false;

export async function wireClassic() {
  if (wired) return;
  wired = true;
  await on<ClassicStarted>("classic-started", (p) => {
    state.active = true;
    state.current = p;
    state.trace = [];
    state.result = undefined;
    state.error = undefined;
    state.cancelled = false;
    notify();
  });
  await on<ClassicTrace>("classic-trace", (p) => {
    state.trace.push(p.line);
    notify();
  });
  await on<ClassicFinished>("classic-finished", (p) => {
    state.active = false;
    if (p.outcome === "done") state.result = p.result;
    else if (p.outcome === "failed") state.error = p.message;
    else state.cancelled = true;
    notify();
  });
}
