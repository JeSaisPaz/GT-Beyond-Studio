// Publish: the mod's page as the Workshop will show it, edited in place, what is still missing, and sending it.

import type { App, Area, OpenArea, Tool } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, fact, group, textField } from "../../fields.js";
import { has, t } from "../../i18n.js";

interface Info {
  login: string | null;
  id: string;
  name: string;
  version: string;
  description: string;
  from: string;
  license: string;
  picture: boolean;
}

interface Check {
  ready: boolean;
  missing: Problem[];
  changes: string[] | null;
}

interface Sent {
  version: string;
  review_state: string;
  review_reason: string | null;
  pulled: boolean;
}

interface Progress {
  phase: "" | "checking" | "signing_in" | "sending";
  sent: number;
  total: number;
  address?: string;
}

const LOOK_EVERY = 500;
const PICTURES = ["png", "jpg", "jpeg", "svg", "tga"];

/** A problem in the words of the window's language, where it has them. */
const said = (p: Problem): Problem => (has(`publish.problem.${p.code}`) ? { ...p, code: "", message: t(`publish.problem.${p.code}`) } : p);

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const page = h("div.publish");
  holder.append(page);
  let info: Info | null = null;
  let check: Check | null = null;
  let checked = "";
  let checking = false;
  let versions: Sent[] | null = null;
  let offline = "";
  let progress: Progress | null = null;
  let picture = "";
  let pictureOf = "";

  /** Counts what the author wrote; an older answer must not bring back what stood there before. */
  let edits = 0;

  /** Shows what was written at once, for the page is drawn anew while the mod is checked. */
  function wrote<K extends "name" | "version" | "id" | "description" | "from" | "license">(key: K, value: string | null, save: () => Promise<unknown>): void {
    edits++;
    if (info) info[key] = value ?? "";
    void save().then((done) => {
      if (done === null) update();
    });
  }

  const set = (key: "name" | "version" | "id" | "description", value: string | null) => wrote(key, value, () => app.set("mod.toml", [key], value));

  async function update(): Promise<void> {
    const before = edits;
    const reply = await app.ask<Info>("publish_info");
    if (!reply.ok || !reply.value) return app.problems(reply.problems);
    if (before !== edits) return; // the change that was just written brings the next answer
    info = reply.value;
    const file = app.project.files.find((f) => f.file === "icon.png");
    const wanted = file ? `${file.size} ${file.modified}` : "";
    if (wanted !== pictureOf) {
      pictureOf = wanted;
      if (picture) URL.revokeObjectURL(picture);
      picture = file ? URL.createObjectURL(new Blob([await app.bytes(file.file)], { type: "image/png" })) : "";
    }
    draw();
    if (versions === null && !offline) void look();
    await recheck();
  }

  /** Builds the mod once for each state of the project; one at a time, and not while it is being sent. */
  async function recheck(): Promise<void> {
    if (checking || progress || checked === app.project.revision) return;
    checking = true;
    checked = app.project.revision;
    draw();
    const reply = await app.ask<Check>("publish_check");
    check = reply.value ?? { ready: false, missing: reply.problems, changes: null };
    checking = false;
    draw();
    app.refresh();
    await recheck();
  }

  /** What became of the versions that were sent. */
  async function look(): Promise<void> {
    offline = "";
    const reply = await app.ask<{ login: string | null; versions: Sent[] }>("publish_state");
    if (reply.value) {
      versions = reply.value.versions;
      if (info) info.login = reply.value.login;
    } else {
      versions = [];
      offline = reply.problems[0]?.message ?? "";
    }
    draw();
  }

  /** Runs a command that talks to the Workshop and shows how far it is. */
  async function talk<T>(name: string): Promise<T | null> {
    progress = { phase: "checking", sent: 0, total: 0 };
    app.problems([]);
    draw();
    app.refresh();
    let over = false;
    const watch = async () => {
      const reply = await app.ask<Progress>("publish_progress");
      if (over) return;
      if (reply.value?.phase) progress = reply.value;
      draw();
      window.setTimeout(() => void watch(), LOOK_EVERY);
    };
    window.setTimeout(() => void watch(), LOOK_EVERY);
    const reply = await app.ask<T>(name);
    over = true;
    progress = null;
    if (!reply.ok) app.problems(reply.problems.map(said));
    draw();
    app.refresh();
    return reply.value ?? null;
  }

  async function send(): Promise<void> {
    const sent = await talk<{ version: string; review_state: string }>("publish");
    checked = "";
    await look();
    await update();
    if (sent) app.problems([{ code: "", message: t(sent.review_state === "approved" ? "publish.sentLive" : "publish.sentWaiting", { version: sent.version }), severity: "good" }]);
  }

  async function signIn(): Promise<void> {
    if (await talk("workshop_sign_in")) {
      checked = "";
      await look();
      await update();
    }
  }

  async function signOut(): Promise<void> {
    await app.ask("workshop_sign_out");
    versions = null;
    checked = "";
    await update();
  }

  async function choosePicture(): Promise<void> {
    const source = await app.choose({ kind: "file", title: t("publish.choosePicture"), types: PICTURES });
    if (source) await app.run("set_picture", { source });
  }

  /** Goes where a problem is mended. */
  function go(p: Problem): void {
    const car = /^cars\/([^/]+)\//.exec(p.file ?? "")?.[1];
    if (car) return app.select("cars", car);
    const key = p.code === "E_NO_PICTURE" || p.code === "E_BAD_PICTURE" ? "picture" : p.key === "source" ? "from" : p.key;
    page.querySelector<HTMLElement>(`[data-key="${CSS.escape(key ?? "")}"]`)?.focus();
  }

  function description(value: string): HTMLElement {
    const text = h("textarea", { "data-key": "description", rows: 3, maxlength: 4000, onchange: () => set("description", text.value.trim() || null) });
    text.defaultValue = value;
    return h("label.field", {}, h("span", {}, t("publish.description")), text);
  }

  function missing(): HTMLElement {
    if (checking || !check) return h("p.note", {}, t("publish.checking"));
    if (!check.missing.length) return h("p.ready", {}, icon("check"), t("publish.ready"));
    return h("ul.missing", {}, ...check.missing.map((p, at) => {
      const warning = p.severity === "warning";
      const mark = icon(warning ? "triangle-alert" : "circle-alert");
      /** The page or the Cars area has the place; another file is only named. */
      const goes = /^(cars\/|icon\.png$|mod\.toml$)/.test(p.file ?? "");
      const what = h("span", {}, said(p).message, p.file && !goes ? h("em", {}, ` ${p.file}`) : null);
      return h(`li.${warning ? "warning" : "error"}`, {}, goes
        ? h("button", { type: "button", "data-key": `missing.${at}`, onclick: () => go(p) }, mark, what, icon("chevron-right"))
        : h("div", {}, mark, what));
    }));
  }

  function draw(): void {
    if (!info) return;
    const changes = check?.changes;
    fill(page,
      h("section.card", {},
        h("button.cover", { type: "button", "data-key": "picture", title: t("publish.choosePicture"), "aria-label": t("publish.choosePicture"), onclick: () => void choosePicture() },
          picture ? h("img", { src: picture, alt: "" }) : icon("image"), h("span", {}, t("publish.choosePicture"))),
        h("div.about", {},
          textField({ key: "name", label: t("publish.name"), value: info.name, change: (v) => set("name", v) }),
          h("div.pair", {},
            textField({ key: "version", label: t("publish.version"), value: info.version, change: (v) => set("version", v) }),
            textField({ key: "id", label: t("publish.id"), value: info.id, change: (v) => set("id", v) })),
          description(info.description),
          textField({ key: "from", label: t("publish.from"), value: info.from, absent: t("publish.fromExample"), change: (v) => wrote("from", v, () => app.run("set_origin", { from: v ?? "" })) }),
          textField({ key: "license", label: t("publish.license"), value: info.license, absent: t("publish.licenseExample"), change: (v) => wrote("license", v, () => app.run("set_origin", { license: v ?? "" })) }))),
      group(t("publish.missing"), missing()),
      group(t("publish.changes"), changes?.length
        ? h("ul.changes", {}, ...changes.map((area) => h("li", {}, has(`publish.area.${area}`) ? t(`publish.area.${area}`) : area)))
        : h("p.note", {}, t(changes ? "publish.changesNothing" : "publish.changesUnknown"))));
    fill(panel,
      group(t("publish.workshop"),
        fact(t("publish.account"), info.login ?? t("publish.nobody")),
        progress ? doing(progress) : buttons(
          button(t("publish.send"), () => void send(), { kind: "main", icon: "upload", key: "send", disabled: !check?.ready || checking }),
          info.login ? button(t("publish.signOut"), () => void signOut(), { key: "sign-out" }) : button(t("publish.signIn"), () => void signIn(), { key: "sign-in" })),
        h("p.note", {}, t("publish.gate"))),
      group(t("publish.sent"),
        offline ? h("p.wrong", {}, offline) : null,
        ...(versions?.length
          ? versions.map(version)
          : [h("p.note", {}, t(info.login ? "publish.sentNone" : "publish.sentSignIn"))])));
  }

  function doing(now: Progress): HTMLElement {
    const megabytes = (bytes: number) => Math.round(bytes / (1 << 20));
    return h("div.doing", { role: "status" },
      h("p", {}, t(`publish.phase.${now.phase || "checking"}`)),
      now.total ? h("progress", { max: now.total, value: now.sent }) : h("progress"),
      now.total ? h("p.note", {}, t("publish.megabytes", { sent: megabytes(now.sent), total: megabytes(now.total) })) : null,
      now.address ? h("p.note.address", {}, t("publish.noBrowser"), " ", h("span", {}, now.address)) : null,
      buttons(button(t("cancel"), () => void app.ask("publish_cancel"), { key: "cancel", icon: "x" })));
  }

  function version(sent: Sent): HTMLElement {
    const state = sent.pulled ? "pulled" : sent.review_state;
    return h(`div.version.${state}`, {},
      fact(sent.version, has(`publish.state.${state}`) ? t(`publish.state.${state}`) : state),
      sent.review_reason ? h("p.note", {}, sent.review_reason) : null);
  }

  return {
    update: () => void update(),
    tools(): Tool[] {
      return [
        { id: "send", icon: "upload", label: t("publish.send"), disabled: !!progress || checking || !check?.ready, run: () => void send() },
        { id: "again", icon: "refresh-cw", label: t("publish.again"), disabled: !!progress || checking, run: () => {
          checked = "";
          app.problems([]);
          void look();
          void update();
        } },
      ];
    },
    close: () => {
      if (progress) void app.ask("publish_cancel");
      if (picture) URL.revokeObjectURL(picture);
    },
  };
}

export const publish: Area = { id: "publish", icon: "upload", open };
