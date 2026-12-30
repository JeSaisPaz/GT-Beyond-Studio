// The Studio's own settings.

import { call, choose } from "../bridge.js";
import { h } from "../dom.js";
import { button, buttons, chooseField, pathField, textField } from "../fields.js";
import { LANGUAGES, t } from "../i18n.js";
import { communityButtons, openTutorials } from "./tutorials.js";

export interface Settings {
  language?: string | null;
  author?: string | null;
  game?: string | null;
  blender?: string | null;
  git?: string | null;
  /** Where new mods go unless their author says otherwise. */
  mods?: string;
}

/** Shows the settings and waits until they are closed. */
export async function settingsDialog(): Promise<void> {
  const settings = (await call<Settings>("read_settings")).value ?? {};
  const doctor = h("ul.doctor");
  const look = async () => {
    const found = (await call<{ name: string; ok: boolean; detail: string | null }[]>("doctor")).value ?? [];
    doctor.replaceChildren(...found.map((one) => h(`li.${one.ok ? "good" : "bad"}`, {},
      h("span", {}, t(`doctor.${one.name}`)), h("b", {}, one.ok ? t("doctor.there") : t("doctor.missing")), h("em", {}, one.detail ?? ""))));
  };
  const set = (name: string) => (value: string | null) => void call("set_setting", { name, value }).then(look);
  const place = (name: "game" | "blender" | "git", kind: "folder" | "file") => pathField({
    key: name, label: t(`settings.${name}`), value: settings[name] ?? "", absent: t("settings.found"),
    pick: () => choose({ kind, title: t(`settings.${name}`) }), change: set(name),
  });
  const dialog = h("dialog.settings", {},
    h("h2", {}, t("settings")),
    chooseField({
      key: "language", label: t("settings.language"), value: settings.language ?? "",
      choices: [["", t("settings.system")], ...Object.entries(LANGUAGES)], change: (value) => set("language")(value || null),
    }),
    textField({ key: "author", label: t("start.author"), value: settings.author ?? "", change: set("author") }),
    place("game", "folder"), place("blender", "file"), place("git", "file"),
    h("h3", {}, t("doctor")), doctor,
    buttons(button(t("tutorials"), openTutorials, { icon: "book-open", key: "tutorials" }), ...communityButtons(), button(t("close"), () => dialog.close(), { kind: "main" })));
  document.body.append(dialog);
  void look();
  dialog.showModal();
  await new Promise((closed) => dialog.addEventListener("close", closed, { once: true }));
  dialog.remove();
}
