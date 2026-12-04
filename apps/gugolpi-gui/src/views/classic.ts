// Vista Clásico: lanzar los binarios originales (Super PI Mod 1.5 XS, wPrime 1.55) y ver la
// cifra que dan ellos.

import { api } from "../api";
import { classicState, subscribeClassic } from "../classic-session";
import type { ClassicState } from "../classic-session";
import { esc, fmtSeconds } from "../format";
import type { AppContext, View } from "../main";
import { sessionState, subscribe } from "../session";
import type { ClassicProgramInfo, ClassicRequest, ClassicRun } from "../types";

const STATUS_LABEL: Record<ClassicProgramInfo["status"], string> = {
  intact: "original intacto",
  missing: "no incluido",
  modified: "MODIFICADO",
};

const VERIFICATION: Record<ClassicRun["verification"], { label: string; cls: string }> = {
  passed: { label: "correcta", cls: "ok" },
  failed: { label: "FALLIDA", cls: "fail" },
  unverified: { label: "sin verificar", cls: "warn" },
};

function resultHtml(run: ClassicRun): string {
  const v = VERIFICATION[run.verification];
  const loops = run.loops ?? [];
  return `
    <h2>${esc(run.name)} ${esc(run.version)} · ${esc(run.test)}${run.program === "wprime" ? ` · ${run.threads} hilo(s)` : ""}</h2>
    <div class="stats">
      <div class="stat"><div class="v">${esc(fmtSeconds(run.seconds))}</div><div class="k">Tiempo del original · ${esc(run.time_text)}</div></div>
      <div class="stat"><div class="v"><span class="badge ${v.cls}">${v.label}</span></div><div class="k">Verificación${run.errors !== undefined ? ` · ${run.errors} errores` : ""}</div></div>
      ${run.checksum ? `<div class="stat"><div class="v mono">${esc(run.checksum)}</div><div class="k">Checksum de Super PI</div></div>` : ""}
      <div class="stat"><div class="v"><span class="badge ${run.hidden ? "ok" : "muted"}">${run.hidden ? "oculta" : "visible"}</span></div><div class="k">Ventana · lanzador ${esc(fmtSeconds(run.launcher_seconds, 1))}</div></div>
    </div>
    <div class="hint">${esc(run.verification_detail)}.</div>
    ${run.host_support === "emulated" ? `<div class="hint">Windows en ARM lo ejecuta emulado: el tiempo no es comparable.</div>` : ""}
    <div class="hint">El tiempo lo cronometra el programa original; no lleva score_version ni se guarda en el historial.</div>
    ${loops.length ? `<h3>Iteraciones</h3><div class="log">${loops.map((l) => `${l.index === 0 ? "Valor inicial" : `Loop ${String(l.index).padStart(2)}`.padEnd(13)}: ${l.cumulative_seconds.toFixed(3).padStart(9)} s acumulados`).join("\n")}</div>` : ""}
  `;
}

export class ClassicView implements View {
  private program: string;
  private unsubscribe: (() => void)[] = [];
  private root?: HTMLElement;
  private lastError = "";

  constructor(private ctx: AppContext) {
    this.program = ctx.classic.programs[0]?.id ?? "superpi";
  }

  mount(container: HTMLElement) {
    this.root = container;
    this.renderShell();
    this.unsubscribe = [subscribeClassic((s) => this.renderLive(s)), subscribe(() => this.renderLive(classicState()))];
  }

  unmount() {
    this.unsubscribe.forEach((u) => u());
    this.unsubscribe = [];
  }

  private info(): ClassicProgramInfo | undefined {
    return this.ctx.classic.programs.find((p) => p.id === this.program) ?? this.ctx.classic.programs[0];
  }

  /** Por qué no se puede lanzar el programa elegido, o cadena vacía si se puede. */
  private blocked(): string {
    const info = this.info();
    if (this.ctx.classic.host_support === "unsupported") return "Los originales son programas de Windows para x86: el modo clásico sólo se puede ejecutar en Windows.";
    if (!info) return "No hay programas en el catálogo.";
    if (info.status === "missing") return `El binario de ${info.name} no está entre los recursos de la aplicación.`;
    if (info.status === "modified") return `El binario de ${info.name} no es el original (su SHA-256 no coincide): no se ejecuta.`;
    return "";
  }

  private renderShell() {
    if (!this.root) return;
    const info = this.info();
    const logical = this.ctx.summary.system.logical_cpus;
    const blocked = this.blocked();
    this.root.innerHTML = `
      <h1 class="page-title">Clásico</h1>
      <p class="page-sub">Ejecuta los binarios originales, sin modificar, y devuelve el tiempo que cronometran ellos. Es la única cifra que es «la de Super PI» o «la de wPrime».</p>
      <div class="modules">
        ${this.ctx.classic.programs.map((p) => `
          <button class="module ${p.id === this.program ? "selected" : ""}" data-program="${esc(p.id)}">
            <span class="name">${esc(p.name)}</span><span class="compat">${esc(p.version)}</span>
            <p>${esc(STATUS_LABEL[p.status])} · ${esc(p.tests[0] ?? "")}${p.tests.length > 1 ? ` a ${esc(p.tests[p.tests.length - 1])}` : ""}</p>
          </button>`).join("")}
      </div>
      ${blocked ? `<div class="error">${esc(blocked)}</div>` : ""}
      ${this.ctx.classic.host_support === "emulated" ? `<div class="hint">Windows en ARM ejecuta los originales emulados: el tiempo no es comparable con el de una CPU x86.</div>` : ""}
      <div class="grid two">
        <div class="card">
          <h2>Opciones</h2>
          <form id="classic-form" class="form">
            <label class="field">Test
              <select name="test">${(info?.tests ?? []).map((t) => `<option value="${esc(t)}" ${t === info?.default_test ? "selected" : ""}>${esc(t)}</option>`).join("")}</select>
            </label>
            ${info?.threaded ? `<label class="field">Hilos
              <select name="threads"><option value="">todos (${logical})</option>${[1, 2, 4, 8, 16, 32, 64].filter((n) => n < logical).map((n) => `<option value="${n}">${n}</option>`).join("")}</select>
            </label>` : ""}
            <label class="field check"><input type="checkbox" name="show" /> Mostrar la ventana del programa</label>
          </form>
          <div class="actions">
            <button class="btn primary" id="btn-classic-run">Ejecutar</button>
            <button class="btn danger" id="btn-classic-cancel" disabled>Cancelar</button>
            <span class="hint">${info?.threaded ? "wPrime tarda unos segundos en arrancar antes de empezar el test." : "Super PI es de un solo hilo."}</span>
          </div>
          <div id="classic-error"></div>
        </div>
        <div class="card">
          <h2>En curso</h2>
          <div id="classic-live"><div class="empty">Sin ejecución en curso.</div></div>
        </div>
      </div>
      <div class="card" id="classic-result" style="margin-top:18px; display:none"></div>
    `;
    this.root.querySelectorAll<HTMLButtonElement>(".module").forEach((b) =>
      b.addEventListener("click", () => {
        if (classicState().active) return;
        this.program = b.dataset.program ?? this.program;
        this.lastError = "";
        this.renderShell();
        this.renderLive(classicState());
      }),
    );
    this.root.querySelector("#btn-classic-run")?.addEventListener("click", () => void this.start());
    this.root.querySelector("#btn-classic-cancel")?.addEventListener("click", () => void api.cancel());
  }

  private request(): ClassicRequest {
    const form = this.root?.querySelector<HTMLFormElement>("#classic-form");
    const data = new FormData(form ?? undefined);
    const threads = Number(data.get("threads") ?? "");
    return {
      program: this.program,
      test: String(data.get("test") ?? this.info()?.default_test ?? ""),
      threads: this.info()?.threaded && threads > 0 ? threads : null,
      show: data.get("show") === "on",
    };
  }

  private async start() {
    this.lastError = "";
    try {
      await api.startClassic(this.request());
    } catch (err) {
      this.lastError = String(err);
      this.renderLive(classicState());
    }
  }

  private renderLive(s: ClassicState) {
    if (!this.root) return;
    // Los módulos de GugolPi y el modo clásico comparten la reserva de ejecución.
    const busy = s.active || sessionState().active;
    const runBtn = this.root.querySelector<HTMLButtonElement>("#btn-classic-run");
    const cancelBtn = this.root.querySelector<HTMLButtonElement>("#btn-classic-cancel");
    if (runBtn) runBtn.disabled = busy || this.blocked() !== "";
    if (cancelBtn) cancelBtn.disabled = !s.active;
    this.root.querySelectorAll<HTMLSelectElement | HTMLInputElement>("#classic-form select, #classic-form input").forEach((el) => (el.disabled = busy));
    const errorBox = this.root.querySelector("#classic-error");
    if (errorBox) {
      const errors = [this.lastError, s.error ?? ""].filter(Boolean);
      errorBox.innerHTML = errors.length ? `<div class="error">${errors.map(esc).join("<br>")}</div>` : "";
    }
    const live = this.root.querySelector("#classic-live");
    if (live) {
      const log = `<div class="log">${s.trace.map(esc).join("\n")}</div>`;
      if (s.active) {
        live.innerHTML = `
          <div><strong>${esc(s.current?.name ?? "")}</strong><span class="hint"> · ${esc(s.current?.test ?? "")}</span></div>
          <div class="progress indeterminate"><div></div></div>
          <div class="hint">El original no informa de su avance: se espera a que termine.</div>${log}`;
        const box = live.querySelector(".log");
        if (box) box.scrollTop = box.scrollHeight;
      } else if (s.cancelled) {
        live.innerHTML = `<div class="empty">Ejecución cancelada.</div>`;
      } else if (s.result || s.error) {
        live.innerHTML = `<div class="hint">${s.result ? "Terminado." : "Terminó con error."}</div>${log}`;
      } else {
        live.innerHTML = `<div class="empty">Sin ejecución en curso.</div>`;
      }
    }
    const card = this.root.querySelector<HTMLElement>("#classic-result");
    if (card) {
      card.style.display = s.result ? "" : "none";
      card.innerHTML = s.result ? resultHtml(s.result) : "";
    }
  }
}
