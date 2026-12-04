// Punto de entrada: navegación por vistas y arranque de la sesión de eventos.

import { api } from "./api";
import { subscribeClassic, wireClassic } from "./classic-session";
import { esc } from "./format";
import { subscribe, wireSession } from "./session";
import type { Catalog, ClassicCatalog, SystemSummary } from "./types";
import { ClassicView } from "./views/classic";
import { HistoryView } from "./views/history";
import { RunView } from "./views/run";
import { SuitesView } from "./views/suites";
import { SystemView } from "./views/system";

export interface View {
  mount(container: HTMLElement): void;
  unmount?(): void;
}

export interface AppContext {
  catalog: Catalog;
  classic: ClassicCatalog;
  summary: SystemSummary;
}

const routes: { id: string; label: string; icon: string }[] = [
  { id: "run", label: "Ejecutar", icon: "▶" },
  { id: "suites", label: "Suites", icon: "☰" },
  { id: "classic", label: "Clásico", icon: "⌂" },
  { id: "history", label: "Historial", icon: "◷" },
  { id: "system", label: "Sistema", icon: "⚙" },
];

async function main() {
  const app = document.getElementById("app");
  if (!app) return;
  app.innerHTML = `<div class="empty">Cargando GugolPi…</div>`;
  let ctx: AppContext;
  try {
    const [catalog, summary, classic] = await Promise.all([api.catalog(), api.systemSummary(), api.classicCatalog()]);
    ctx = { catalog, summary, classic };
  } catch (err) {
    app.innerHTML = `<div class="error">No se pudo iniciar: ${esc(String(err))}</div>`;
    return;
  }
  await wireSession();
  await wireClassic();

  app.innerHTML = `
    <nav class="nav">
      <div class="brand"><div class="brand-icon">π</div><div><h1>GugolPi</h1><small>v${esc(ctx.summary.tool.version)} · score ${ctx.summary.tool.score_version}</small></div></div>
      ${routes.map((r) => `<a href="#${r.id}" data-route="${r.id}"><span>${r.icon}</span>${r.label}</a>`).join("")}
      <div class="spacer"></div>
      <div class="status" id="nav-status">En reposo</div>
    </nav>
    <main class="content" id="content"></main>`;
  const content = document.getElementById("content") as HTMLElement;
  const status = document.getElementById("nav-status") as HTMLElement;
  // Sólo puede haber una ejecución a la vez: de un módulo o de un original.
  const running: { module?: string; classic?: string } = {};
  const showStatus = () => {
    const what = running.module ?? running.classic;
    status.textContent = what ? `Ejecutando ${what}` : "En reposo";
    status.classList.toggle("busy", what !== undefined);
  };
  subscribe((s) => {
    running.module = s.active ? (s.current?.job ?? "…") : undefined;
    showStatus();
  });
  subscribeClassic((s) => {
    running.classic = s.active ? `${s.current?.name ?? "…"} ${s.current?.test ?? ""}`.trim() : undefined;
    showStatus();
  });

  const views: Record<string, View> = {
    run: new RunView(ctx),
    suites: new SuitesView(ctx),
    classic: new ClassicView(ctx),
    history: new HistoryView(ctx),
    system: new SystemView(ctx),
  };
  let current: View | undefined;
  const navigate = () => {
    const id = location.hash.replace("#", "") || "run";
    const view = views[id] ?? views.run;
    current?.unmount?.();
    content.innerHTML = "";
    view.mount(content);
    current = view;
    document.querySelectorAll<HTMLAnchorElement>(".nav a").forEach((a) => a.classList.toggle("active", a.dataset.route === (views[id] ? id : "run")));
  };
  window.addEventListener("hashchange", navigate);
  navigate();
}

void main();
