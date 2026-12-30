// The first page: a new mod, open one, or go on with one of the last.

import type { Project } from "../app.js";
import { call, choose, type Problem, type Reply } from "../bridge.js";
import { h, icon } from "../dom.js";
import { button, buttons, pathField, textField } from "../fields.js";
import { problemText, t } from "../i18n.js";
import { idFrom } from "../ids.js";
import { communityButtons, openTutorials } from "./tutorials.js";
import type { Settings } from "./settings.js";

interface Recent {
  folder: string;
  there: boolean;
  id: string | null;
  name: string | null;
}

/** The id of a mod of that name. */
const idOf = (name: string): string => idFrom(name, "mod", "-", 64);

export async function startPage(options: { begin(reply: Reply<Project>): Promise<boolean>; settings(): Promise<void> }): Promise<HTMLElement> {
  const [recent, settings] = await Promise.all([call<Recent[]>("recent_projects"), call<Settings>("read_settings")]);
  const said = h("div.said", { role: "alert" });
  const complain = (problems: Problem[]) =>
    said.replaceChildren(...problems.map((p) => h("p", {}, problemText(p))));
  const go = async (reply: Promise<Reply<Project>>) => {
    const answer = await reply;
    if (!(await options.begin(answer))) complain(answer.problems);
  };
  const openFolder = async () => {
    const folder = await choose({ kind: "folder", title: t("start.open") });
    if (folder) await go(call<Project>("open_project", { folder }));
  };

  const wish = { name: "", id: "", author: settings.value?.author ?? "", folder: "" };
  /** Where the mod goes when no folder is chosen. */
  const usual = () => [settings.value?.mods ?? "", wish.id || idOf(wish.name) || "…"].join(settings.value?.mods?.includes("\\") ? "\\" : "/");
  const placeFolder = () => (make.querySelector<HTMLInputElement>("[data-key=folder]")!.placeholder = usual());
  const make = h("form.new-mod", {
    hidden: true,
    onsubmit: (event: Event) => {
      event.preventDefault();
      void go(call<Project>("new_project", { ...wish, id: wish.id || idOf(wish.name), folder: wish.folder || undefined }));
    },
  },
  h("h2", {}, t("start.new")),
  textField({ key: "name", label: t("start.name"), change: (value) => {
    wish.name = value ?? "";
    make.querySelector<HTMLInputElement>("[data-key=id]")!.placeholder = idOf(wish.name);
    placeFolder();
  } }),
  textField({ key: "id", label: t("start.id"), change: (value) => {
    wish.id = value ?? "";
    placeFolder();
  } }),
  textField({ key: "author", label: t("start.author"), value: wish.author, change: (value) => (wish.author = value ?? "") }),
  pathField({ key: "folder", label: t("start.folder"), absent: usual(), pick: () => choose({ kind: "folder", title: t("start.folder") }), change: (value) => (wish.folder = value ?? "") }),
  h("p.note", {}, t("start.folderNote")),
  buttons(h("button.main", { type: "submit", "data-key": "create" }, t("start.create")), button(t("cancel"), () => showForm(false))));

  const list = recent.value ?? [];
  const recents = h("section.recent", {},
    h("h2", {}, t("start.recent")),
    list.length === 0 ? h("p.note", {}, t("start.none")) : h("ul", {}, ...list.map((one) => {
      const item = h("li", {},
        h("button.mod", { type: "button", disabled: !one.there, onclick: () => void go(call<Project>("open_project", { folder: one.folder })) },
          h("b", {}, one.name ?? one.folder.split(/[\\/]/).pop() ?? one.folder), h("em", {}, one.there ? one.folder : t("start.gone", { folder: one.folder }))),
        h("button.plain", { type: "button", title: t("start.forget"), onclick: () => {
          item.remove();
          void call("forget_project", { folder: one.folder });
        } }, icon("x")));
      return item;
    })));
  const showForm = (on: boolean) => {
    make.hidden = !on;
    recents.hidden = on;
    if (on) make.querySelector<HTMLInputElement>("[data-key=name]")!.focus();
  };

  const tile = (name: string, label: string, note: string, run: () => void) =>
    h("button.tile", { type: "button", "data-tile": name, onclick: run }, h("span.tray", {}, icon(name)), h("b", {}, label), h("em", {}, note));
  return h("div.start", {},
    h("header", {}, h("img.logo", { src: "/icons/logo.svg", alt: "GT Beyond" }), h("span.studio", {}, "Studio"),
      h("button.plain", { type: "button", title: t("settings"), onclick: () => void options.settings() }, icon("settings"))),
    h("div.start-body", {},
      h("div.tiles", {}, tile("folder-plus", t("start.new"), t("start.newNote"), () => showForm(true)), tile("folder-open", t("start.open"), t("start.openNote"), () => void openFolder()),
        tile("book-open", t("tutorials"), t("tutorials.note"), openTutorials),
        buttons(...communityButtons())),
      h("div.side", {}, make, recents, said)));
}
