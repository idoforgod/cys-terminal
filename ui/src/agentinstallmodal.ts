// AUTOINSTALL-A(0.15.3) — 동의 화면 + 진행 표시(DOM). 판정·문구는 ./agentinstall(bun test), 설치·기록은 백엔드(src/agent_install.rs).
// 불변식: 이 화면의 어떤 실패도 앱 기동을 막지 않는다 — 시작 경로는 await 하지 않고(void) 부르며, 모든 invoke 실패는 화면 안에서만 알린다.
// 모든 문자열은 textContent 로 넣는다(공급사 출력·경로가 HTML 로 해석되지 않게).
import {
  BTN_DONE,
  BTN_INSTALL,
  BTN_NOT_NOW,
  BTN_RETRY,
  CLI_ORDER,
  CONSENT_TITLE,
  defaultTicks,
  disclosureLines,
  failedDetailLines,
  installEnabled,
  needsRetry,
  retryKeys,
  runDone,
  selectedKeys,
  shouldOpenAtStart,
  toggleTick,
  verdictLabel,
  type CliInfo,
  type CliKey,
  type InstallView,
  type RunSnapshot,
  type Ticks,
} from "./agentinstall";

export type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
export type Listen = (name: string, handler: (e: { payload: unknown }) => void) => Promise<() => void>;

const POLL_MS = 1000;
let isOpen = false;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** 시작 때 한 번(void 로 부른다): 백엔드가 auto_show 이고 다른 모달이 없을 때만 연다. 실패는 무음. */
export async function agentInstallAutoFlow(invoke: Invoke, listen: Listen): Promise<void> {
  try {
    if (isOpen) return;
    const view = (await invoke("agent_install_view")) as InstallView;
    if (!shouldOpenAtStart(view, document.querySelector(".modal-overlay") !== null)) return;
    openAgentInstallModal(view, invoke, listen);
  } catch {
    /* 기동을 막지 않는다 — 다음 기동 또는 상단 [CLI 설치] 단추로 다시 열 수 있다 */
  }
}

/** 상단 [CLI 설치] 단추: 기록과 무관하게 언제나 연다(진행 중이면 진행 표시로). */
export async function agentInstallMenuFlow(invoke: Invoke, listen: Listen): Promise<void> {
  if (isOpen) return;
  let view: InstallView;
  try {
    view = (await invoke("agent_install_view")) as InstallView;
  } catch (e) {
    window.alert(`CLI 설치 화면을 열지 못했습니다: ${String(e)}`);
    return;
  }
  openAgentInstallModal(view, invoke, listen);
}

function openAgentInstallModal(view: InstallView, invoke: Invoke, listen: Listen): void {
  isOpen = true;
  const ov = el("div", "modal-overlay agent-install-overlay");
  const box = el("div", "modal agent-install");
  ov.appendChild(box);
  let unlisten: (() => void) | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;
  let mode: "consent" | "progress" = view.running ? "progress" : "consent";

  const close = (fromConsent: boolean) => {
    if (timer !== null) clearInterval(timer);
    if (unlisten) unlisten();
    document.removeEventListener("keydown", onKey);
    ov.remove();
    isOpen = false;
    // 동의 화면을 단추 없이 떠났다 = "closed"(아무것도 설치하지 않는다). 진행 화면을 닫아도 설치는 계속된다.
    if (fromConsent) void invoke("agent_install_consent", { action: "closed", selected: [] }).catch(() => {});
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") close(mode === "consent");
  };
  ov.addEventListener("click", (e) => {
    if (e.target === ov) close(mode === "consent");
  });
  document.addEventListener("keydown", onKey);

  const showProgress = () => {
    mode = "progress";
    const poll = async () => {
      try {
        const s = (await invoke("agent_install_status")) as { running: boolean; result: RunSnapshot | null };
        renderProgress(box, s.result, invoke, () => close(false), restart);
        if (runDone(s.result) && !s.running && timer !== null) {
          clearInterval(timer);
          timer = null;
        }
      } catch {
        /* 다음 주기에 다시 묻는다 */
      }
    };
    const restart = () => {
      if (timer === null) timer = setInterval(() => void poll(), POLL_MS);
      void poll();
    };
    listen("agent-install-done", () => void poll())
      .then((u) => {
        if (isOpen) unlisten = u;
        else u();
      })
      .catch(() => {});
    restart();
  };

  if (mode === "progress") {
    showProgress();
  } else {
    renderConsent(box, view, invoke, {
      notNow: () => {
        void invoke("agent_install_consent", { action: "not_now", selected: [] }).catch(() => {});
        close(false);
      },
      install: async (keys: CliKey[], setError: (m: string) => void) => {
        try {
          await invoke("agent_install_consent", { action: "install_selected", selected: keys });
          showProgress();
        } catch (e) {
          setError(`설치를 시작하지 못했습니다: ${String(e)}`);
        }
      },
    });
  }
  document.body.appendChild(ov);
  setTimeout(() => (box.querySelector(".modal-no") as HTMLElement | null)?.focus(), 50);
}

function renderConsent(
  box: HTMLElement,
  view: InstallView,
  invoke: Invoke,
  on: { notNow: () => void; install: (keys: CliKey[], setError: (m: string) => void) => Promise<void> },
): void {
  box.replaceChildren();
  box.appendChild(el("h3", undefined, CONSENT_TITLE));
  let ticks: Ticks = defaultTicks(view.clis);
  const list = el("div", "ai-clis");
  const btnInstall = el("button", "modal-yes", BTN_INSTALL);
  const refresh = () => {
    btnInstall.disabled = !installEnabled(view.clis, ticks);
  };
  const ordered: CliInfo[] = CLI_ORDER.map((k) => view.clis.find((c) => c.key === k)).filter((c): c is CliInfo => !!c);
  for (const c of ordered) {
    const row = el("div", "ai-cli");
    const head = el("label", "ai-cli-head");
    const cb = el("input");
    cb.type = "checkbox";
    cb.checked = ticks[c.key];
    cb.disabled = c.present;
    cb.addEventListener("change", () => {
      ticks = toggleTick(ticks, c.key);
      refresh();
    });
    head.appendChild(cb);
    head.appendChild(el("strong", undefined, ` ${c.display}`));
    head.appendChild(el("span", "ai-vendor", ` — ${c.vendor}`));
    if (c.present) head.appendChild(el("span", "ai-present", ` (이미 설치됨${c.version ? `: ${c.version}` : ""})`));
    row.appendChild(head);
    row.appendChild(el("div", "ai-src", `설치 스크립트: ${c.source_url}`));
    row.appendChild(el("code", "ai-cmd", c.command));
    const terms = el("div", "ai-terms", "약관: ");
    c.terms.forEach((u, i) => {
      const a = el("a", undefined, u);
      a.href = "#";
      a.addEventListener("click", (e) => {
        e.preventDefault();
        void invoke("agent_install_open_terms", { cli: c.key, index: i }).catch(() => {});
      });
      terms.appendChild(a);
      if (i < c.terms.length - 1) terms.appendChild(document.createTextNode(" · "));
    });
    row.appendChild(terms);
    list.appendChild(row);
  }
  box.appendChild(list);
  const notes = el("div", "ai-notes");
  for (const line of disclosureLines()) notes.appendChild(el("p", undefined, line));
  box.appendChild(notes);
  const err = el("p", "ai-error");
  err.hidden = true;
  box.appendChild(err);
  const btns = el("div", "modal-btns");
  const btnNo = el("button", "modal-no", BTN_NOT_NOW);
  btnNo.addEventListener("click", () => on.notNow());
  btnInstall.addEventListener("click", () => {
    btnInstall.disabled = true;
    void on.install(selectedKeys(view.clis, ticks), (m) => {
      err.textContent = m;
      err.hidden = false;
      refresh();
    });
  });
  btns.appendChild(btnNo);
  btns.appendChild(btnInstall);
  box.appendChild(btns);
  refresh();
}

function renderProgress(
  box: HTMLElement,
  run: RunSnapshot | null,
  invoke: Invoke,
  onClose: () => void,
  restartPoll: () => void,
): void {
  box.replaceChildren();
  box.appendChild(el("h3", undefined, CONSENT_TITLE));
  const list = el("div", "ai-clis");
  if (!run) list.appendChild(el("p", undefined, "설치를 준비하고 있습니다…"));
  for (const k of CLI_ORDER) {
    const c = run?.clis[k];
    if (!c || c.verdict === "declined") continue;
    const row = el("div", `ai-cli ai-${c.verdict}`);
    row.appendChild(el("strong", undefined, k));
    row.appendChild(el("span", "ai-verdict", ` ${verdictLabel(c.verdict)}`));
    if (c.version) row.appendChild(el("div", "ai-src", c.version));
    if (c.path) row.appendChild(el("div", "ai-src", c.path));
    if (needsRetry(c.verdict)) {
      const lines = failedDetailLines(c.detail);
      if (lines.length > 0) row.appendChild(el("pre", "ai-detail", lines.join("\n")));
    }
    list.appendChild(row);
  }
  box.appendChild(list);
  const btns = el("div", "modal-btns");
  const failed = retryKeys(run);
  if (failed.length > 0) {
    const retry = el("button", "modal-no", BTN_RETRY);
    retry.addEventListener("click", () => {
      retry.disabled = true;
      void invoke("agent_install_retry", { selected: failed })
        .then(() => restartPoll())
        .catch((e) => {
          retry.disabled = false;
          window.alert(`다시 시도하지 못했습니다: ${String(e)}`);
        });
    });
    btns.appendChild(retry);
  }
  const done = el("button", "modal-yes", BTN_DONE);
  done.addEventListener("click", onClose);
  btns.appendChild(done);
  box.appendChild(btns);
  if (run && !runDone(run)) box.appendChild(el("p", "ai-note", "창을 닫아도 설치는 계속됩니다. 상단 [CLI 설치] 단추로 다시 볼 수 있습니다."));
}
