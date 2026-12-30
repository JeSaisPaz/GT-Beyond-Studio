// Test: the mod in the real game, and what the game says.

import type { App, Area, OpenArea, Tool } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, fact, group } from "../../fields.js";
import { problemText, t } from "../../i18n.js";
import { showPicture } from "../../shell/picture.js";
import { settingsDialog } from "../../shell/settings.js";

interface State {
  running: boolean;
  status: number | null;
  lines: string[];
  next: number;
  /** While the cars of liveries are painted. */
  starting: { done: number; total: number } | null;
}

const LOOK_EVERY = 500;
const MOST_LINES = 5000;

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const log = h("ol.log", { tabindex: 0, "aria-label": t("test.log") });
  const empty = h("div.empty", {}, h("p", {}, t("test.empty")), h("p.note", {}, t("test.emptyNote")));
  const painting = h("div.empty", { hidden: true });
  holder.append(log, empty, painting);
  let state: State = { running: false, status: null, lines: [], next: 0, starting: null };
  let working = false;
  let everything = false;
  let timer = 0;

  /** One look at a time: two would write the same lines. */
  let looking = false;
  async function look(): Promise<void> {
    if (looking) return;
    looking = true;
    const reply = await app.ask<State>("game_state", { from: state.next, everything });
    looking = false;
    if (!reply.ok || !reply.value) return;
    const before = state.running;
    const atEnd = log.scrollTop + log.clientHeight > log.scrollHeight - 40;
    if (reply.value.next < state.next) { // another game began
      log.replaceChildren();
      state.next = 0;
      return look();
    }
    state = reply.value;
    log.append(...state.lines.map((line) => h(`li${kindOf(line)}`, {}, line)));
    while (log.childElementCount > MOST_LINES) log.firstElementChild!.remove();
    empty.hidden = log.childElementCount > 0;
    if (atEnd && state.lines.length) log.scrollTop = log.scrollHeight;
    if (before !== state.running) {
      app.refresh();
      void draw();
    }
    window.clearTimeout(timer);
    if (state.running) timer = window.setTimeout(() => void look(), LOOK_EVERY);
  }

  /** One thing at a time; the tools are off meanwhile. */
  const busy = (say: string, work: () => Promise<unknown>) => () => void (async () => {
    working = true;
    app.say(t(say));
    app.refresh();
    await work();
    working = false;
    app.say("");
    app.refresh();
    await look();
    await draw();
  })();

  /** Paints the cars of liveries first, which takes seconds for each: says how far it is, and can be stopped. */
  async function start(): Promise<void> {
    let over = false;
    const watch = async (): Promise<void> => {
      const now = (await app.ask<State>("game_state", { from: state.next, everything })).value?.starting;
      if (over) return;
      if (now?.total) {
        app.say("");
        empty.hidden = log.hidden = true;
        painting.hidden = false;
        fill(painting, h("div.doing", { role: "status" },
          h("p", {}, t("test.painting", { n: Math.min(now.done + 1, now.total), total: now.total })), h("progress", { max: now.total, value: now.done }),
          buttons(button(t("cancel"), () => void app.ask("stop_game"), { icon: "x", key: "test.cancel" }))));
      }
      window.setTimeout(() => void watch(), LOOK_EVERY);
    };
    void watch();
    const reply = await app.ask<{ problems?: Problem[] }>("start_game");
    over = true;
    painting.hidden = true;
    log.hidden = false;
    empty.hidden = log.childElementCount > 0;
    if (reply.problems[0]?.code !== "E_CANCELLED") app.problems(reply.ok ? reply.value?.problems ?? [] : reply.problems);
  }

  async function draw(): Promise<void> {
    const found = await app.ask<{ data: string; program: string }>("find_game");
    const ended = state.status === null ? null : fact(t("test.ended"), state.status === 0 ? t("test.endedWell") : t("test.endedBadly", { status: state.status }));
    panel.replaceChildren(
      group(t("test.game"),
        fact(t("test.state"), state.running ? t("test.running") : t("test.notRunning")), ended,
        found.ok ? fact(t("test.place"), found.value!.data) : h("p.wrong", {}, problemText(found.problems[0]!)),
        !found.ok && h("div.buttons", {}, h("button.small", { type: "button", onclick: () => void settingsDialog().then(draw) }, icon("settings"), t("settings")))),
      group(t("test.save"), h("p.note", {}, t("test.saveNote"))));
  }

  const shot = async () => {
    const taken = await app.run<{ picture: string; data: string }>("screenshot");
    if (!taken) return;
    showPicture(taken.data, t("test.shot"));
  };

  void look();
  return {
    update: () => {
      // A game may have been started from another page.
      if (!state.running) void look();
      void draw();
    },
    tools(): Tool[] {
      return [
        state.running
          ? { id: "stop", icon: "square", label: t("test.stop"), disabled: working, run: busy("test.stopping", () => app.run("stop_game")) }
          : { id: "start", icon: "play", label: t("test.start"), disabled: working, run: busy("test.starting", start) },
        { id: "reload", icon: "refresh-cw", label: t("test.reload"), disabled: working || !state.running, run: busy("test.reloading", async () => {
          const said = await app.run<string>("reload_game");
          if (said) app.problems([{ code: "", message: said, severity: "good" }]);
        }) },
        { id: "shot", icon: "camera", label: t("test.shot"), disabled: working || !state.running, run: busy("test.shooting", shot) },
        { id: "everything", icon: "scroll-text", label: t("test.everything"), on: everything, run: () => {
          // The log begins again with the other choice.
          everything = !everything;
          log.replaceChildren();
          state = { ...state, next: 0 };
          app.refresh();
          void look();
        } },
        { id: "check", icon: "check", label: t("test.check"), apart: true, disabled: working, run: busy("test.checking", async () => {
          const checked = await app.run<{ problems: unknown[] }>("check");
          if (checked && checked.problems.length === 0) app.problems([{ code: "", message: t("test.good"), severity: "good" }]);
        }) },
      ];
    },
    close() {
      window.clearTimeout(timer);
      if (!painting.hidden) void app.ask("stop_game");
    },
  };
}

/** The game's log has no levels everywhere; these words are what an author looks for. */
function kindOf(line: string): "" | ".error" | ".warning" {
  if (/\b(error|failed|fatal|refused|exception)\b/i.test(line)) return ".error";
  return /\bwarn(ing)?\b/i.test(line) ? ".warning" : "";
}

export const test: Area = { id: "test", icon: "play", open };
