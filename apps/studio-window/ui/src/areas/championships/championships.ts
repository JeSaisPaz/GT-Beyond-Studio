// Championships: rounds as cards in order, points and prizes below, the chosen thing's properties on the right.
// Selections: `<cup>`, `<cup>/round/<n>`, `<cup>/round/<n>/opponent/<n>`, `<cup>/prize/<n>`, `<cup>/points/<n>`.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button } from "../../fields.js";
import { number, t } from "../../i18n.js";
import { idFrom } from "../../ids.js";
import { championshipPanel, opponentPanel, placeName, pointsPanel, prizePanel, problemText, roundPanel, type PanelContext } from "./panels.js";
import { courseName, loadCatalogue, paintCourse, pickCourse, roundCourseId } from "./pickers.js";
import type { Catalogue, Championship, Course, CoursesInfo, EntryInfo, Selection } from "./types.js";

/** The championships of the open mod, for the tree. */
let entries: EntryInfo[] = [];
let entriesFolder = "";
let entriesKey = "";

function tree(app: App): TreeNode[] {
  if (entriesFolder !== app.project.folder) {
    entriesFolder = app.project.folder;
    entriesKey = "";
    entries = [];
  }
  return [{
    id: "",
    label: t("championships.title"),
    icon: "trophy",
    children: entries.map((entry) => ({
      id: entry.id,
      label: entry.name,
      icon: "flag",
      wrong: entry.problems.length > 0,
    })),
  }];
}

async function look(app: App): Promise<void> {
  const reply = await app.ask<EntryInfo[]>("championship_list");
  if (!reply.ok || !reply.value) return;
  entriesFolder = app.project.folder;
  entriesKey = JSON.stringify(reply.value);
  entries = reply.value;
}

function parseSelection(id: string | null): Selection | null {
  if (!id) return null;
  const parts = id.split("/");
  const champ = parts[0]!;
  if (parts.length < 2) return { champ, at: "root" };
  if (parts[1] === "round" && parts[2] !== undefined) {
    const round = Number(parts[2]);
    if (!Number.isFinite(round)) return { champ, at: "root" };
    if (parts[3] === "opponent" && parts[4] !== undefined) return { champ, at: "opponent", round, opponent: Number(parts[4]) };
    return { champ, at: "round", round };
  }
  if (parts[1] === "prize" && parts[2] !== undefined) return { champ, at: "prize", place: Number(parts[2]) };
  if (parts[1] === "points" && parts[2] !== undefined) return { champ, at: "points", place: Number(parts[2]) };
  return { champ, at: "root" };
}

function slug(name: string, taken: Set<string>): string {
  const base = idFrom(name, "cup", "-", 32);
  let id = base;
  for (let n = 2; taken.has(id); n++) {
    const suffix = `-${n}`;
    id = `${base.slice(0, 32 - suffix.length).replace(/[-.]+$/g, "")}${suffix}`;
  }
  return id;
}

function roundLaps(laps: number): string {
  return laps === 1 ? t("championships.lapOne") : t("championships.laps", { n: laps });
}

function ordinal(at: number): string {
  return placeName(at);
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  let courses: Course[] | null = null;
  let pictures = false;
  let coursesLoad: Promise<CoursesInfo> | null = null;
  let catalogue: Catalogue | null = null;
  let catalogueLoad: Promise<Catalogue> | null = null;
  let working = false;
  let dragging: { champ: string; from: number } | null = null;
  let alive = true;
  let entriesBusy = false;

  function loadCourses(): Promise<CoursesInfo> {
    if (courses) return Promise.resolve({ courses, pictures });
    coursesLoad ||= app.ask<CoursesInfo>("championship_courses").then((reply) => {
      const value = reply.ok && reply.value ? reply.value : { courses: [], pictures: false };
      courses = value.courses;
      pictures = value.pictures;
      if (alive) render();
      return value;
    });
    return coursesLoad;
  }

  function loadCars(): Promise<Catalogue> {
    if (catalogue) return Promise.resolve(catalogue);
    catalogueLoad ||= loadCatalogue(app).then((value) => {
      catalogue = value;
      if (alive) render();
      return value;
    });
    return catalogueLoad;
  }

  async function loadEntries(): Promise<void> {
    if (entriesBusy) return;
    entriesBusy = true;
    try {
      const reply = await app.ask<EntryInfo[]>("championship_list");
      if (!alive || !reply.ok || !reply.value) return;
      const next = reply.value;
      const key = JSON.stringify(next);
      if (entriesFolder !== app.project.folder) {
        entriesFolder = app.project.folder;
        entriesKey = "";
      }
      if (key === entriesKey) return;
      entries = next;
      entriesKey = key;
      render();
      app.refresh();
    } finally {
      entriesBusy = false;
    }
  }

  function carName(id: string | undefined): string {
    if (!id) return "";
    return catalogue?.cars.find((car) => car.id === id)?.name ?? id;
  }

  function makerName(id: string | undefined): string {
    if (!id) return "";
    return catalogue?.makers.find((maker) => maker.id === id)?.name ?? id;
  }

  function chosen(): { entry: EntryInfo; sel: Selection } | null {
    const sel = parseSelection(app.selected("championships"));
    const picked = sel ? entries.find((entry) => entry.id === sel.champ) : undefined;
    if (picked && sel) return { entry: picked, sel };
    const first = entries[0];
    if (!first) return null;
    return { entry: first, sel: { champ: first.id, at: "root" } };
  }

  function problemsText(problems: Problem[]): HTMLElement[] {
    return problems.map((problem) => h(`p.problem-inline.${problem.severity === "warning" ? "warning" : "error"}`, {},
      icon(problem.severity === "warning" ? "triangle-alert" : "circle-alert"),
      h("span", {}, problemText(problem))));
  }

  function roundProblems(entry: EntryInfo, index: number): Problem[] {
    const start = `rounds.${index}`;
    return entry.problems.filter((problem) => problem.key === start || problem.key?.startsWith(`${start}.`));
  }

  function awardProblems(entry: EntryInfo, at: number): Problem[] {
    const points = `points.${at}`;
    const prize = `prizes.${at}`;
    return entry.problems.filter((problem) => problem.key === points || problem.key === prize || problem.key?.startsWith(`${prize}.`));
  }

  async function removeChampionship(id: string): Promise<void> {
    if (await app.run("remove_championship", { championship: id })) {
      await loadEntries();
      app.select("championships", null);
    }
  }

  async function removeRound(id: string, data: Championship, round: number): Promise<void> {
    if (await app.run("remove_round", { championship: id, round })) {
      await loadEntries();
      const left = data.rounds.length - 1;
      app.select("championships", left > 0 ? `${id}/round/${Math.min(round, left - 1)}` : id);
    }
  }

  async function removeOpponent(id: string, round: number, opponent: number): Promise<void> {
    if (await app.run("remove_opponent", { championship: id, round, opponent })) {
      await loadEntries();
      app.select("championships", `${id}/round/${round}`);
    }
  }

  async function removePrize(id: string, place: number): Promise<void> {
    if (await app.run("remove_prize", { championship: id, place })) {
      await loadEntries();
      app.select("championships", id);
    }
  }

  async function addRound(id: string): Promise<void> {
    const entry = entries.find((one) => one.id === id);
    if (!entry?.data) return;
    const picked = await pickCourse(app, loadCourses, null);
    if (!picked) return;
    const reverse = picked.id.startsWith("r_");
    const course = reverse ? picked.id.slice(2) : picked.id;
    const index = entry.data.rounds.length;
    const fields: Record<string, unknown> = { championship: id, course, reverse, laps: 1 };
    if (index > 0) fields.after = index - 1;
    if (await app.run("add_round", fields)) {
      await loadEntries();
      app.select("championships", `${id}/round/${index}`);
    }
  }

  async function moveRound(id: string, from: number, to: number): Promise<void> {
    if (from === to) return;
    if (await app.run("move_round", { championship: id, from, to })) {
      await loadEntries();
      app.select("championships", `${id}/round/${to}`);
    }
  }

  function nameDialog(options: {
    title: string;
    label: string;
    initial: string;
    confirm: string;
    onSubmit(name: string): Promise<boolean>;
  }): void {
    let value = options.initial;
    const input = h("input", {
      type: "text", "data-key": "dialog.name", spellcheck: "false", value: options.initial,
      oninput: () => (value = input.value),
    });
    const form = h("form", {
      onsubmit: (event: Event) => {
        event.preventDefault();
        const name = value.trim();
        if (!name) {
          input.focus();
          return;
        }
        void (async () => {
          if (await options.onSubmit(name)) dialog.close();
        })();
      },
    },
      h("h2", {}, icon("trophy"), options.title),
      h("label.field", {}, h("span", {}, options.label), input),
      h("div.buttons", {}, h("button.main", { type: "submit", "data-key": "dialog.ok" }, options.confirm), button(t("cancel"), () => dialog.close())));
    const dialog = h("dialog.name-copy", {}, form);
    document.body.append(dialog);
    dialog.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        dialog.close();
      }
    });
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    dialog.showModal();
    input.focus();
    input.select();
  }

  function addDialog(): void {
    nameDialog({
      title: t("championships.addTitle"),
      label: t("championships.name"),
      initial: "",
      confirm: t("championships.add"),
      async onSubmit(name) {
        const id = slug(name, new Set(entries.map((entry) => entry.id)));
        if (!(await app.run("add_championship", { id, name }))) return false;
        await loadEntries();
        app.select("championships", id);
        return true;
      },
    });
  }

  function copyDialog(entry: EntryInfo): void {
    nameDialog({
      title: t("championships.copy"),
      label: t("championships.nameCopy"),
      initial: t("championships.copyName", { name: entry.name }),
      confirm: t("championships.copy"),
      async onSubmit(name) {
        const id = slug(name, new Set(entries.map((one) => one.id)));
        if (!(await app.run("copy_championship", { championship: entry.id, id, name }))) return false;
        await loadEntries();
        app.select("championships", id);
        return true;
      },
    });
  }

  async function tryInGame(): Promise<void> {
    if (working) return;
    working = true;
    const state = await app.ask<{ running: boolean }>("game_state", { from: 0 });
    const running = !!(state.ok && state.value?.running);
    app.say(t(running ? "championships.reloading" : "championships.starting"));
    app.refresh();
    if (running) {
      const said = await app.run<string>("reload_game");
      if (said) app.problems([{ code: "", message: String(said), severity: "warning" }]);
    } else if ((await app.run("start_game")) !== null) {
      const title = entries.find((entry) => entry.id === parseSelection(app.selected("championships"))?.champ)?.name ?? entries[0]?.name;
      if (title) app.problems([{ code: "", message: t("championships.where", { title }), severity: "good" }]);
    }
    working = false;
    app.say("");
    app.refresh();
  }

  function roundCard(entry: EntryInfo, data: Championship, index: number, sel: Selection): HTMLElement {
    const one = data.rounds[index]!;
    const id = entry.id;
    const selected = sel.at === "round" ? sel.round === index : sel.at === "opponent" && sel.round === index;
    const courseId = roundCourseId(one);
    const figure = h("figure.track", {}, h("span.track-none", {}, icon("flag")), h("img.track-img", { alt: "" }));
    if (courses) paintCourse(app, one.course, figure.querySelector<HTMLImageElement>("img.track-img")!, { courses, pictures });
    const meta = h("div.round-meta", {},
      h("span", {}, roundLaps(one.laps)),
      one.player_car ? h("span", {}, t("championships.playerCarValue", { car: carName(one.player_car) })) : null);
    const opponents = h("ul.opponents", {},
      ...one.opponents.map((opponent, at) => h("li", {},
        h("button.chip", {
          type: "button", "data-key": `round.${index}.opponent.${at}`,
          "aria-selected": String(sel.at === "opponent" && sel.round === index && sel.opponent === at),
          onclick: (event: Event) => {
            event.stopPropagation();
            app.select("championships", `${id}/round/${index}/opponent/${at}`);
          },
          onkeydown: (event: KeyboardEvent) => {
            if (event.key === "Delete" || event.key === "Backspace") {
              event.preventDefault();
              event.stopPropagation();
              void removeOpponent(id, index, at);
            }
          },
        }, icon("car"), h("span", {}, carName(opponent.car)), h("em", {}, String(opponent.skill))))));
    if (one.opponents.length === 0) opponents.append(h("li.note", {}, t("championships.noOpponents")));
    const inline = problemsText(roundProblems(entry, index));
    const card = h("li.round-card", {
      "data-key": `round.${index}`, "data-round": index, role: "button", tabindex: 0, draggable: "true",
      "aria-selected": String(selected),
      onclick: () => app.select("championships", `${id}/round/${index}`),
      ondragstart: (event: DragEvent) => {
        dragging = { champ: id, from: index };
        card.classList.add("dragging");
        if (event.dataTransfer) {
          event.dataTransfer.effectAllowed = "move";
          event.dataTransfer.setData("text/plain", String(index));
        }
      },
      ondragover: (event: DragEvent) => {
        if (!dragging || dragging.champ !== id || dragging.from === index) return;
        event.preventDefault();
        if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
        card.classList.add("over");
      },
      ondragleave: () => card.classList.remove("over"),
      ondrop: (event: DragEvent) => {
        event.preventDefault();
        card.classList.remove("over");
        const source = dragging;
        dragging = null;
        if (!source || source.champ !== id || source.from === index) return;
        void moveRound(id, source.from, index);
      },
      ondragend: () => {
        dragging = null;
        card.classList.remove("dragging", "over");
      },
      onkeydown: (event: KeyboardEvent) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          app.select("championships", `${id}/round/${index}`);
        } else if (event.key === "Delete" || event.key === "Backspace") {
          event.preventDefault();
          void removeRound(id, data, index);
        } else if (event.key === "ArrowUp" && event.altKey) {
          event.preventDefault();
          void moveRound(id, index, Math.max(0, index - 1));
        } else if (event.key === "ArrowDown" && event.altKey) {
          event.preventDefault();
          void moveRound(id, index, Math.min(data.rounds.length - 1, index + 1));
        } else if (event.key === "ArrowUp" && index > 0) {
          event.preventDefault();
          holder.querySelector<HTMLElement>(`[data-key="round.${index - 1}"]`)?.focus();
          app.select("championships", `${id}/round/${index - 1}`);
        } else if (event.key === "ArrowDown" && index + 1 < data.rounds.length) {
          event.preventDefault();
          holder.querySelector<HTMLElement>(`[data-key="round.${index + 1}"]`)?.focus();
          app.select("championships", `${id}/round/${index + 1}`);
        }
      },
    },
      h("span.drag", { "aria-hidden": "true" }, icon("grip-vertical")),
      h("span.round-num", {}, String(index + 1)),
      figure,
      h("div.round-main", {},
        h("b.course-name", {}, courseName(courses, courseId)),
        meta,
        opponents,
        inline.length ? h("div.round-problems", {}, ...inline) : null));
    return card;
  }

  function prizeSummary(prize: { credits?: number; car?: string }): string {
    const parts: string[] = [];
    if (prize.credits != null) parts.push(`${number(prize.credits)} ${t("championships.unitCredits")}`);
    if (prize.car) parts.push(carName(prize.car));
    return parts.length ? parts.join(" · ") : "—";
  }

  function awardsSection(entry: EntryInfo, data: Championship, sel: Selection): HTMLElement {
    const id = entry.id;
    const rows = Math.max(data.points.length, data.prizes.length, 1);
    const list = h("ol.awards", {}, ...Array.from({ length: rows }, (_, at) => {
      const hasPoints = at < data.points.length;
      const hasPrize = at < data.prizes.length;
      const points = h("button.points-cell", {
        type: "button", "data-key": `award.points.${at}`, disabled: !hasPoints,
        "aria-selected": String(sel.at === "points" && sel.place === at),
        onclick: () => app.select("championships", `${id}/points/${at}`),
        onkeydown: (event: KeyboardEvent) => {
          if (event.key === "Delete" || event.key === "Backspace") {
            event.preventDefault();
            event.stopPropagation();
            if (data.points.length > 1) {
              void (async () => {
                if (await app.run("change_championship", { championship: id, points: data.points.filter((_, place) => place !== at) })) {
                  await loadEntries();
                  app.select("championships", id);
                }
              })();
            }
          }
        },
      }, h("b", {}, hasPoints ? number(data.points[at]!) : "—"), h("em", {}, t("championships.points")));
      const prize = h("button.prize-cell", {
        type: "button", "data-key": `award.prize.${at}`, disabled: !hasPrize,
        "aria-selected": String(sel.at === "prize" && sel.place === at),
        onclick: () => hasPrize && app.select("championships", `${id}/prize/${at}`),
        onkeydown: (event: KeyboardEvent) => {
          if ((event.key === "Delete" || event.key === "Backspace") && hasPrize) {
            event.preventDefault();
            event.stopPropagation();
            void removePrize(id, at);
          }
        },
      }, h("span", {}, hasPrize ? prizeSummary(data.prizes[at]!) : t("championships.noPrize")));
      const notes = problemsText(awardProblems(entry, at));
      return h("li.award-row", {}, h("span.place", {}, ordinal(at)), points, prize, notes.length ? h("div.award-problems", {}, ...notes) : null);
    }));
    const general = entry.problems.filter((problem) => problem.key === "points" || problem.key === "prizes");
    const head = h("div.section-head", {},
      h("h3", {}, t("championships.pointsAndPrizes")),
      h("div.section-actions", {},
        button(t("championships.addPlace"), () => void (async () => {
          const points = [...data.points, 0];
          if (await app.run("change_championship", { championship: id, points })) {
            await loadEntries();
            app.select("championships", `${id}/points/${points.length - 1}`);
          }
        })(), { icon: "plus", disabled: data.points.length >= 4, key: "add-points-place" }),
        button(t("championships.addPrize"), () => void (async () => {
          const place = data.prizes.length;
          if (await app.run("add_prize", { championship: id })) {
            await loadEntries();
            app.select("championships", `${id}/prize/${place}`);
          }
        })(), { icon: "plus", disabled: data.prizes.length >= 4, key: "add-prize" })));
    return h("section.awards-section", {}, head, general.length ? h("div.section-problems", {}, ...problemsText(general)) : null, list);
  }

  function renderView(): void {
    const previous = holder.querySelector<HTMLElement>(".champ-scroll");
    const scrolled = previous?.scrollTop ?? 0;
    const scroll = { top: scrolled };
    if (!alive) return;
    const picked = chosen();
    if (!picked) {
      fill(holder, h("div.champ", {},
        h("div.empty", {}, h("p", {}, t("championships.none")),
          button(t("championships.add"), () => addDialog(), { kind: "main", icon: "plus", key: "add-empty" }))));
      return;
    }
    const { entry, sel } = picked;
    const problemsAll = entry.problems;
    if (!entry.data) {
      fill(holder, h("div.champ", {},
        h("header.champ-head", {}, h("div.champ-title", {}, h("h2", {}, entry.name))),
        h("div.champ-scroll", {},
          h("div.champ-broken", {},
            h("p.wrong", {}, t("championships.broken")),
            ...problemsText(problemsAll),
            button(t("championships.remove"), () => void removeChampionship(entry.id), { icon: "trash-2" })))));
      return;
    }
    const data = entry.data;
    const rootFields = new Set(["name", "description", "picture", "drivers", "entry_fee", "repeat", "entry"]);
    const isRootField = (key: string | undefined): boolean => !!key && (rootFields.has(key) || key.startsWith("entry."));
    // The properties show the root fields when the championship itself is chosen; otherwise the header says them.
    const general = problemsAll.filter((problem) => (sel.at === "root" ? !problem.key : !problem.key || isRootField(problem.key))
      && !problem.key?.startsWith("rounds.") && !problem.key?.startsWith("prizes.") && !problem.key?.startsWith("points."));
    const head = h("header.champ-head", {},
      h("div.champ-title", {}, h("h2", {}, data.name || entry.id), data.description ? h("p.champ-desc", {}, data.description) : null),
      general.length ? h("div.champ-problems", {}, ...problemsText(general)) : null);
    const roundsHead = h("div.section-head", {},
      h("h3", {}, t("championships.rounds")),
      button(t("championships.addRound"), () => void addRound(entry.id), { icon: "plus", key: "add-round" }));
    const roundCount = problemsAll.filter((problem) => problem.key === "rounds");
    const roundsBody = data.rounds.length === 0
      ? h("div.empty-inline", {}, h("p", {}, t("championships.noRounds")), button(t("championships.addRound"), () => void addRound(entry.id), { kind: "main", icon: "plus", key: "add-round-empty" }))
      : h("ol.rounds", {}, ...data.rounds.map((_, at) => roundCard(entry, data, at, sel)));
    const roundsSection = h("section.rounds-section", {}, roundsHead,
      data.rounds.length > 0 && roundCount.length ? h("div.section-problems", {}, ...problemsText(roundCount)) : null, roundsBody);
    const body = h("div.champ-scroll", {},
      h("div.champ-body", {}, roundsSection, awardsSection(entry, data, sel)));
    fill(holder, h("div.champ", {}, head, body));
    const next = holder.querySelector<HTMLElement>(".champ-scroll");
    if (next) next.scrollTop = scroll.top;
  }

  function renderPanel(): void {
    const picked = chosen();
    if (!picked) {
      panel.replaceChildren();
      return;
    }
    const { entry, sel } = picked;
    if (!entry.data) {
      fill(panel, h("p.note", {}, t("championships.broken")), ...entry.problems.map((problem) => h("p.wrong", {}, problemText(problem))));
      return;
    }
    const ctx: PanelContext = {
      app, entry, data: entry.data, sel, courses, get catalogue() { return catalogue; },
      loadCourses, loadCatalogue: loadCars,
      carName, makerName,
      problems: (match) => entry.problems.filter((problem) => match(problem.key)),
      async run(name, fields) {
        const ok = await app.run(name, fields);
        if (ok) await loadEntries();
        return !!ok;
      },
    };
    let rows: HTMLElement[];
    if (sel.at === "round") rows = roundPanel(ctx);
    else if (sel.at === "opponent") rows = opponentPanel(ctx);
    else if (sel.at === "prize") rows = prizePanel(ctx);
    else if (sel.at === "points") rows = pointsPanel(ctx);
    else rows = championshipPanel(ctx);
    fill(panel, ...rows);
  }

  function render(): void {
    renderView();
    renderPanel();
  }

  function currentChampionship(): EntryInfo | undefined {
    return chosen()?.entry;
  }

  const onKey = (event: KeyboardEvent): void => {
    if (!alive || event.defaultPrevented) return;
    const target = event.target as HTMLElement;
    if (target.closest("input, select, textarea, dialog")) return;
    if (event.key === "Escape") {
      const selected = parseSelection(app.selected("championships"));
      if (!selected || selected.at === "root") return;
      event.preventDefault();
      if (selected.at === "opponent") app.select("championships", `${selected.champ}/round/${selected.round}`);
      else app.select("championships", selected.champ);
    }
  };
  holder.addEventListener("keydown", onKey);
  panel.addEventListener("keydown", onKey);

  void loadEntries();
  void loadCourses();
  void loadCars();

  return {
    update() {
      if (entriesFolder !== app.project.folder) {
        entriesFolder = app.project.folder;
        entriesKey = "";
        entries = [];
      }
      render();
      void loadEntries();
    },
    tools(): Tool[] {
      const entry = currentChampionship();
      const id = entry?.id;
      return [
        { id: "add", icon: "plus", label: t("championships.add"), run: () => addDialog() },
        { id: "copy", icon: "copy", label: t("championships.copy"), disabled: !entry, run: () => entry && copyDialog(entry) },
        { id: "remove", icon: "trash-2", label: t("championships.remove"), disabled: !id, run: () => id && void removeChampionship(id) },
        { id: "add-round", icon: "flag", label: t("championships.addRound"), apart: true, disabled: !entry?.data, run: () => id && void addRound(id) },
        { id: "try", icon: "play", label: t("championships.try"), apart: true, disabled: working, run: () => void tryInGame() },
      ];
    },
    close() {
      alive = false;
      holder.removeEventListener("keydown", onKey);
      panel.removeEventListener("keydown", onKey);
    },
  };
}

export const championships: Area = {
  id: "championships",
  icon: "trophy",
  tree,
  look,
  open,
};
