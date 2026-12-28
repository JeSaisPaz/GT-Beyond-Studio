// Menus: the mod's menu pages, their blocks and how the game lays them out. Pages in the tree, the page in the
// middle as the game shows it, a palette of blocks on the left and the chosen block's properties on the right.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import { fill, h, icon } from "../../dom.js";
import { button, group } from "../../fields.js";
import { language, t } from "../../i18n.js";
import { idFrom } from "../../ids.js";
import {
  KINDS, KIND_ICONS, clipBytes, itemSelection, projectPictures, selectionOf,
  type PageEntry, type PagesInfo,
} from "./model.js";
import { itemPanel, pagePanel, type PanelContext } from "./panels.js";
import { Preview } from "./preview.js";

let cached: PagesInfo = { pages: [], problems: [] };
let shownEntry: PageEntry | null = null;

function tree(app: App): TreeNode[] {
  return [{
    id: "", label: t("menus.title"), icon: "menu",
    children: cached.pages.map((entry) => ({
      id: entry.name,
      label: entry.page?.title ?? entry.name,
      icon: entry.page ? "file" : "triangle-alert",
      note: entry.page && entry.page.items.length ? String(entry.page.items.length) : undefined,
      wrong: entry.problems.length > 0,
    })),
  }];
  void app;
}

function problemShown(problem: PagesInfo["problems"][number]): string {
  if (problem.code === "E_MENU_PARSE") return t("menus.problem.parse");
  if (problem.code === "E_MENU_SIZE") return t("menus.problem.size");
  return problem.message;
}

function uniqueName(taken: string[], base: string): string {
  const clipped = clipBytes(base, 32);
  if (!taken.includes(clipped)) return clipped;
  for (let n = 2; ; n++) {
    const suffix = `_${n}`;
    const name = `${clipBytes(clipped, 32 - suffix.length)}${suffix}`;
    if (!taken.includes(name)) return name;
  }
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const palette = h("aside.menu-palette");
  const workspace = h("div.menu-workspace");
  const problems = h("div.menu-problems", { hidden: true });
  const canvas = h("div");
  const empty = h("div.menu-empty", { hidden: true });
  workspace.append(problems, canvas, empty);
  const root = h("div.menus", {}, palette, workspace);
  holder.append(root);

  let seq = 0;
  let working = false;
  let paletteLang = "";

  const entryOf = (info: PagesInfo): PageEntry | null => {
    const sel = selectionOf(app.selected("menus"));
    return info.pages.find((entry) => entry.name === sel.page) ?? info.pages[0] ?? null;
  };

  const preview = new Preview(canvas, app, {
    pick(page, item) {
      app.select("menus", item === null ? page : itemSelection(page, item));
    },
    enter(page, item) {
      app.select("menus", itemSelection(page, item));
      window.setTimeout(() => panel.querySelector<HTMLElement>("input, select, button")?.focus(), 60);
    },
    add(page, kind, index) {
      void addBlock(page, kind, index);
    },
    move(page, from, to) {
      void moveBlock(page, from, to);
    },
    remove(page, index) {
      void removeBlock(page, index);
    },
  });

  async function refresh(): Promise<void> {
    const mine = ++seq;
    const reply = await app.ask<PagesInfo>("read_pages");
    if (mine !== seq) return;
    if (!reply.ok || !reply.value) {
      cached = { pages: [], problems: reply.problems };
    } else {
      const same = JSON.stringify(reply.value) === JSON.stringify(cached);
      cached = reply.value;
      if (!same) app.refresh();
    }
    render();
  }

  function fixSelection(): boolean {
    const selected = app.selected("menus");
    if (!cached.pages.length) {
      if (selected !== null) {
        app.select("menus", null);
        return true;
      }
      return false;
    }
    const sel = selectionOf(selected);
    const entry = cached.pages.find((one) => one.name === sel.page);
    if (!entry) {
      app.select("menus", cached.pages[0]!.name);
      return true;
    }
    if (sel.item !== null && entry.page && sel.item >= entry.page.items.length) {
      app.select("menus", entry.name);
      return true;
    }
    return false;
  }

  function drawPalette(hasPage: boolean): void {
    if (paletteLang !== language()) {
      paletteLang = language();
      palette.replaceChildren(
        h("h3", {}, h("span", {}, t("menus.palette"))),
        h("p.note", {}, t("menus.paletteNote")),
        h("div.picks.palette-list", {}, ...KINDS.map((kind) => {
          const item = h("button.pick.palette-item", {
            type: "button", draggable: "true", "data-kind": kind, title: t(`menus.kind.${kind}`),
            onclick: () => void addBlock(shownEntry?.name ?? "", kind, null),
            ondragstart: (event: DragEvent) => {
              event.dataTransfer?.setData("text/plain", kind);
              if (event.dataTransfer) event.dataTransfer.effectAllowed = "copy";
              preview.dragKind(kind);
            },
            ondragend: () => preview.dragKind(null),
          }, icon(KIND_ICONS[kind] ?? "file"), h("span", {}, t(`menus.kind.${kind}`)));
          item.dataset.key = `palette.${kind}`;
          return item;
        })));
    }
    for (const one of palette.querySelectorAll<HTMLButtonElement>(".palette-item")) one.disabled = !hasPage;
  }

  function drawProblems(entry: PageEntry | null): void {
    const all = [...(entry?.problems ?? []), ...cached.problems];
    const unique = all.filter((problem, at) => all.findIndex((one) => one.message === problem.message && one.key === problem.key) === at);
    problems.hidden = unique.length === 0;
    if (!unique.length) return;
    fill(problems, icon("circle-alert"), h("ul", {}, ...unique.map((problem) =>
      h(`li${problem.severity === "warning" ? ".warning" : ""}`, {}, h("span", {}, problemShown(problem)),
        problem.key ? h("em", {}, problem.key) : null))));
    const iconBox = problems.querySelector<HTMLElement>(".icon");
    if (iconBox) iconBox.style.color = "var(--bad)";
  }

  function drawEmpty(entry: PageEntry | null): void {
    if (!cached.pages.length) {
      empty.hidden = false;
      fill(empty, h("div.empty", {},
        h("p", {}, t("menus.empty")),
        h("p.note", {}, t("menus.emptyNote")),
        button(t("menus.tool.addPage"), () => void addDialog(), { kind: "main", icon: "plus", key: "empty-add" })));
      return;
    }
    if (!entry) {
      empty.hidden = true;
      return;
    }
    if (!entry.page) {
      empty.hidden = false;
      fill(empty, h("div.empty", {},
        h("p.wrong", {}, t("menus.broken")),
        h("p.note", {}, t("menus.brokenNote"))));
      return;
    }
    if (entry.page.items.length === 0) {
      empty.hidden = false;
      fill(empty, h("div.empty", {},
        h("p", {}, t("menus.emptyPage")),
        h("p.note", {}, t("menus.emptyPageNote")),
        button(t("menus.emptyPageButton"), () => void addBlock(entry.name, "button", null), { kind: "main", icon: "plus", key: "empty-add-block" })));
      return;
    }
    empty.hidden = true;
  }

  function render(): void {
    if (fixSelection()) return;
    const selected = app.selected("menus");
    const sel = selectionOf(selected);
    const entry = entryOf(cached);
    shownEntry = entry;
    const selectedItem = entry?.page && sel.page === entry.name && sel.item !== null && sel.item < entry.page.items.length ? sel.item : null;
    const page = entry?.page ?? null;
    drawPalette(!!page);
    drawProblems(entry);
    preview.show(entry && page ? entry : null, selectedItem);
    drawEmpty(entry);
    if (!entry || !page) {
      fill(panel, group(t("menus.page"), h("p.note", {}, t(entry ? "menus.brokenNote" : "menus.emptyNote"))));
      return;
    }
    const context: PanelContext = {
      app, entry, page, file: entry.file,
      pictures: projectPictures(app),
      pages: cached.pages.flatMap((one) => (one.page ? [one.page] : [])),
    };
    const rows = selectedItem !== null ? itemPanel(context, selectedItem) : pagePanel(context);
    fill(panel, ...rows);
  }

  async function addBlock(pageName: string, kind: string, index: number | null): Promise<void> {
    if (!pageName) return;
    const entry = entryOf(cached);
    if (!entry?.page || entry.name !== pageName) return;
    const at = index ?? entry.page.items.length;
    const done = await app.run("add_item", {
      page: pageName, kind, index,
      text: t(`menus.kind.${kind}`),
    });
    if (!done) return;
    app.select("menus", itemSelection(pageName, at));
  }

  async function moveBlock(pageName: string, from: number, to: number): Promise<void> {
    const done = await app.run("move_item", { page: pageName, from, to });
    if (!done) return;
    app.select("menus", itemSelection(pageName, to));
  }

  async function removeBlock(pageName: string, index: number): Promise<void> {
    const entry = cached.pages.find((one) => one.name === pageName);
    const count = entry?.page?.items.length ?? 0;
    const done = await app.run("remove_item", { page: pageName, index });
    if (!done) return;
    const next = count > 1 ? (index < count - 1 ? index : index - 1) : null;
    app.select("menus", next === null ? pageName : itemSelection(pageName, next));
  }

  function addDialog(): void {
    const field = h("label.field", {}, h("span", {}, t("menus.field.title")),
      h("input", { "data-key": "page.title", type: "text", spellcheck: "false", required: true }));
    const input = field.querySelector<HTMLInputElement>("input")!;
    const said = h("p.wrong", { hidden: true });
    const dialog = h("dialog.add-page", {}, h("form", {
      onsubmit: (event: Event) => {
        event.preventDefault();
        const title = input.value.trim();
        if (!title) return;
        if (new TextEncoder().encode(title).length > 64) {
          said.textContent = t("menus.add.tooLong");
          said.hidden = false;
          return;
        }
        const name = uniqueName(cached.pages.map((one) => one.name), idFrom(title, "page", "_", 32) || "page");
        void (async () => {
          const done = await app.run("add_page", { name, title });
          if (!done) return;
          dialog.close();
          app.select("menus", name);
        })();
      },
    },
    h("h2", {}, icon("menu"), t("menus.tool.addPage")),
    field,
    said,
    h("div.buttons", {}, h("button.main", { type: "submit", "data-key": "add" }, t("menus.add.submit")), button(t("cancel"), () => dialog.close()))));
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
  }

  async function copyCurrent(entry: PageEntry): Promise<void> {
    const base = clipBytes(`${entry.name}_copy`, 32);
    const to = uniqueName(cached.pages.map((one) => one.name), base);
    const title = clipBytes(t("menus.copyTitle", { title: entry.page?.title ?? entry.name }), 64);
    const done = await app.run("copy_page", { page: entry.name, to, title });
    if (!done) return;
    app.select("menus", to);
  }

  function removeDialog(entry: PageEntry): void {
    const dialog = h("dialog.add-page", {}, h("form", {
      onsubmit: (event: Event) => {
        event.preventDefault();
        void (async () => {
          const done = await app.run("remove_page", { page: entry.name });
          if (!done) return;
          dialog.close();
          app.select("menus", null);
        })();
      },
    },
    h("h2", {}, icon("trash-2"), t("menus.remove.title")),
    h("p", {}, t("menus.remove.note", { title: entry.page?.title ?? entry.name })),
    h("div.buttons", {}, h("button.main", { type: "submit", "data-key": "remove" }, t("menus.remove.submit")), button(t("cancel"), () => dialog.close()))));
    document.body.append(dialog);
    dialog.showModal();
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
  }

  async function seeInGame(): Promise<void> {
    working = true;
    app.refresh();
    try {
      const state = await app.ask<{ running: boolean }>("game_state", {});
      const running = state.ok && !!state.value?.running;
      app.say(t(running ? "menus.say.reloading" : "menus.say.starting"));
      const title = current()?.page?.tile.title ?? "";
      if ((await app.run(running ? "reload_game" : "start_game")) !== null && title) app.problems([{ code: "", message: t("menus.where", { title }), severity: "good" }]);
    } finally {
      working = false;
      app.say("");
      app.refresh();
    }
  }

  /** The page the tools work on, even before the next read of the project. */
  function current(): PageEntry | null {
    const sel = selectionOf(app.selected("menus"));
    return cached.pages.find((entry) => entry.name === sel.page) ?? cached.pages[0] ?? null;
  }

  void refresh();

  return {
    update() {
      void refresh();
    },
    tools(): Tool[] {
      const entry = current();
      return [
        { id: "add", icon: "plus", label: t("menus.tool.addPage"), disabled: working, run: () => addDialog() },
        { id: "copy", icon: "copy", label: t("menus.tool.copyPage"), disabled: working || !entry?.page, run: () => void copyCurrent(entry!) },
        { id: "remove", icon: "trash-2", label: t("menus.tool.removePage"), disabled: working || !entry, run: () => entry && removeDialog(entry) },
        { id: "see", icon: "play", label: t("menus.tool.see"), apart: true, disabled: working, run: () => void seeInGame() },
      ];
    },
    close() {
      preview.close();
      cached = { pages: [], problems: [] };
      shownEntry = null;
      paletteLang = "";
    },
  };
}

async function look(app: App): Promise<void> {
  const reply = await app.ask<PagesInfo>("read_pages");
  if (reply.ok && reply.value) cached = reply.value;
}

export const menus: Area = { id: "menus", icon: "menu", tree, look, open };
