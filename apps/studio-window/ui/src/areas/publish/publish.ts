// Publish: the mod's page as the Workshop will show it, edited in place, what is still missing, and sending it.

import type { App, Area, OpenArea, Tool } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, colourField, fact, group, textField } from "../../fields.js";
import { has, problemText, t } from "../../i18n.js";

/** The mod's page on the site, as `page.toml` holds it. */
interface Page {
  bio: string;
  accent: string | null;
  videos: string[];
  repository: string | null;
  shots: string[];
}

interface Info {
  login: string | null;
  id: string;
  name: string;
  version: string;
  description: string;
  from: string;
  license: string;
  picture: boolean;
  author: string;
  /** Null: `page.toml` cannot be read, and the window changes nothing of it. */
  page: Page | null;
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
  github_error: string | null;
  page_state: string | null;
  page_reason: string | null;
}

interface Progress {
  phase: "" | "checking" | "signing_in" | "sending";
  sent: number;
  total: number;
  address?: string;
}

const LOOK_EVERY = 500;
const PICTURES = ["png", "jpg", "jpeg", "svg", "tga"];
const MOST_SHOTS = 8;
const MOST_VIDEOS = 4;
/** What the site draws its lines in when the author chose no colour. */
const SITE_COLOUR = "#7b7e82";

/** A problem in the words of the window's language, where it has them. */
const said = (p: Problem): Problem => {
  const key = [`publish.problem.${p.code}.${p.key}`, `publish.problem.${p.code}`].find(has);
  // A translation names the same address (the account page) and the same file as the Studio's sentence.
  return key ? { ...p, code: "", message: t(key, { address: /https?:\/\/\S+/.exec(p.message)?.[0] ?? "", file: p.file ?? "" }) } : p;
};

/** A bio as the site shows it: each line a paragraph, an https address a link. */
function paragraphs(bio: string): HTMLElement[] {
  return bio.split("\n").map((line) => line.trim()).filter(Boolean).map((line) =>
    h("p", {}, ...line.split(/(https:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]])/).map((part, at) => (at % 2 ? h("span.sheet-link", {}, part) : part))));
}

/** Why the server takes nothing from the repository; a release it refused or puts off comes with its tag and the reason. */
function githubSaid(error: string): string {
  const release = /^(release_refused|release_waits): ([^:]+): (.*)$/s.exec(error);
  if (release) return t(`publish.github.${release[1]!}`, { tag: release[2]!, why: release[3]! });
  return has(`publish.github.${error}`) ? t(`publish.github.${error}`) : t("publish.githubError", { why: error });
}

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
  /** The page's pictures as they are on the disk, by file. */
  const shots = new Map<string, { of: string; url: string }>();

  /** Counts what the author wrote; an older answer must not bring back what stood there before. */
  let edits = 0;

  /** The last write of the page, and whether one was refused since it was last sent. */
  let writing = Promise.resolve();
  let refused = false;
  /** A picture is being taken off: the others keep their places until the page is read again. */
  let removing = false;

  /** Shows what was written at once, for the page is drawn anew while the mod is checked. */
  function wrote<K extends "name" | "version" | "id" | "description" | "from" | "license">(key: K, value: string | null, save: () => Promise<unknown>): void {
    edits++;
    if (info) info[key] = value ?? "";
    void save().then((done) => {
      if (done === null) update();
    });
  }

  const set = (key: "name" | "version" | "id" | "description", value: string | null) => wrote(key, value, () => app.set("mod.toml", [key], value));

  /** As `wrote`, for one thing of the page; "" or an empty list takes it out. */
  function writePage(key: "bio" | "accent" | "videos" | "repository", value: string | string[]): void {
    edits++;
    if (info?.page) info.page = { ...info.page, [key]: value === "" && key !== "bio" ? null : value };
    writing = app.run("set_page", { [key]: value }).then((done) => {
      refused = done === null;
      if (refused) update();
    });
  }

  /**
   * Waits until what was just written on the page is kept. False, once, when it was refused: what stands there is not
   * what the author wrote, and why is on the screen.
   */
  async function pageWritten(): Promise<boolean> {
    await writing;
    const kept = !refused;
    refused = false;
    return kept;
  }

  /** Reads the pictures that are new or changed and lets go of those that left the page. */
  async function loadShots(files: string[]): Promise<void> {
    for (const [file, shot] of shots) {
      if (!files.includes(file)) {
        URL.revokeObjectURL(shot.url);
        shots.delete(file);
      }
    }
    await Promise.all(files.map(async (name) => {
      // Windows does not tell upper from lower case: the folder may be named `Page`.
      const file = app.project.files.find((f) => f.file.toLowerCase() === name.toLowerCase());
      const of = file ? `${file.size} ${file.modified}` : "";
      if (shots.get(name)?.of === of) return;
      const url = file ? URL.createObjectURL(new Blob([await app.bytes(file.file)], { type: "image/png" })) : "";
      const old = shots.get(name)?.url;
      if (old) URL.revokeObjectURL(old);
      shots.set(name, { of, url });
    }));
  }

  async function update(): Promise<void> {
    const before = edits;
    const reply = await app.ask<Info>("publish_info");
    if (!reply.ok || !reply.value) return app.problems(reply.problems);
    if (before !== edits) return; // the change that was just written brings the next answer
    info = reply.value;
    removing = false;
    const file = app.project.files.find((f) => f.file === "icon.png");
    const wanted = file ? `${file.size} ${file.modified}` : "";
    if (wanted !== pictureOf) {
      pictureOf = wanted;
      if (picture) URL.revokeObjectURL(picture);
      picture = file ? URL.createObjectURL(new Blob([await app.bytes(file.file)], { type: "image/png" })) : "";
    }
    await loadShots(info.page?.shots ?? []);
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

  /** What the Workshop made of a page it took; used after sending the mod and after sending the page alone. */
  const pageSaid = (state: string): Problem => ({
    code: "", message: `${t(`publish.pageState.${state}`)}${state === "rejected" ? ` ${t("publish.pageAgain")}` : ""}`,
    // A page the owner refused or took off, sent again unchanged, stays that way.
    severity: state === "rejected" || state === "hidden" ? "warning" : "good",
  });

  async function send(): Promise<void> {
    if (!(await pageWritten())) return;
    const sent = await talk<{ version: string; review_state: string; page?: string; page_problem?: string }>("publish");
    checked = "";
    await look();
    await update();
    if (!sent) return;
    const message = t(sent.review_state === "approved" ? "publish.sentLive" : "publish.sentWaiting", { version: sent.version });
    const all: Problem[] = [{ code: "", message, severity: "good" }];
    if (sent.page) all.push(pageSaid(sent.page));
    if (sent.page_problem) all.push({ code: "", message: t("publish.pageFailed", { why: sent.page_problem }), severity: "warning" });
    app.problems(all);
  }

  async function updatePage(): Promise<void> {
    if (!(await pageWritten())) return;
    const sent = await talk<{ page: string }>("update_page");
    checked = "";
    await look();
    await update();
    if (sent) app.problems([pageSaid(sent.page)]);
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

  async function addShot(): Promise<void> {
    const source = await app.choose({ kind: "file", title: t("publish.addPicture"), types: PICTURES });
    if (source) await app.run("add_shot", { source });
  }

  function removeShot(index: number): void {
    removing = true;
    edits++;
    draw();
    void app.run("remove_shot", { index }).then((done) => {
      if (done !== null) return;
      removing = false;
      draw();
    });
  }

  /** Goes where a problem is mended. */
  function go(p: Problem): void {
    const car = /^cars\/([^/]+)\//.exec(p.file ?? "")?.[1];
    if (car) return app.select("cars", car);
    const key = p.code === "E_NO_PICTURE" || p.code === "E_BAD_PICTURE" ? "picture" : p.key === "source" ? "from" : p.key === "shots" ? "add_shot" : p.key;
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
      const level = p.severity ?? "error";
      const mark = icon({ error: "circle-alert", warning: "triangle-alert", good: "check" }[level]);
      /** The page or the Cars area has the place; another file is only named. */
      const goes = /^(cars\/|page\/|icon\.png$|mod\.toml$|page\.toml$)/.test(p.file ?? "");
      const what = h("span", {}, problemText(said(p)), p.file && !goes ? h("em", {}, ` ${p.file}`) : null);
      return h(`li.${level}`, {}, goes
        ? h("button", { type: "button", "data-key": `missing.${at}`, onclick: () => go(p) }, mark, what, icon("chevron-right"))
        : h("div", {}, mark, what));
    }));
  }

  function pageFields(info: Info): HTMLElement {
    const page = info.page;
    if (!page) return group(t("publish.page"), h("p.wrong", {}, t("publish.pageUnreadable")));
    const bio = h("textarea", { "data-key": "bio", rows: 6, maxlength: 4000, onchange: () => writePage("bio", bio.value.trim()) });
    bio.defaultValue = page.bio;
    const videos = [...page.videos, ...(page.videos.length < MOST_VIDEOS ? [""] : [])];
    const link = (value: string, at: number) => textField({
      key: at ? `videos.${at}` : "videos", label: t("publish.video", { number: at + 1 }), value, absent: t("publish.videoExample"),
      change: (v) => {
        // From what was written last: the other links may have changed since these fields were drawn.
        const links = [...(info.page?.videos ?? [])];
        links[at] = v ?? "";
        writePage("videos", links.filter(Boolean));
      },
    });
    return group(t("publish.page"),
      h("p.note", {}, t("publish.pageNote")),
      h("label.field", {}, h("span", {}, t("publish.bio")), bio, h("em", {}, t("publish.bioNote"))),
      h("div.accent-row", {},
        colourField({ key: "accent", label: t("publish.accent"), value: page.accent ?? SITE_COLOUR,
          input: (v) => holder.querySelector<HTMLElement>(".sheet")?.style.setProperty("--accent", v), change: (v) => writePage("accent", v) }),
        page.accent ? button(t("publish.noColour"), () => writePage("accent", ""), { key: "accent-none", icon: "x" }) : null),
      h("div.field", { role: "group", "aria-label": t("publish.pictures", { count: page.shots.length }) },
        h("span", {}, t("publish.pictures", { count: page.shots.length })),
        h("ul.shelf", {}, ...page.shots.map((file, at) => h("li", {},
          h("img", { src: shots.get(file)?.url, alt: t("publish.picture", { number: at + 1 }) }),
          h("button.plain", { type: "button", "data-key": `remove_shot.${at}`, title: t("publish.removePicture", { number: at + 1 }),
            "aria-label": t("publish.removePicture", { number: at + 1 }), disabled: removing, onclick: () => removeShot(at) }, icon("x"))))),
        buttons(button(t("publish.addPicture"), () => void addShot(), { key: "add_shot", icon: "plus", disabled: page.shots.length >= MOST_SHOTS }))),
      ...videos.map(link),
      textField({ key: "repository", label: t("publish.repository"), value: page.repository ?? "", absent: t("publish.repositoryExample"),
        change: (v) => writePage("repository", v ?? "") }),
      h("p.note", {}, t("publish.repositoryNote", { id: info.id })));
  }

  /** The page as the site draws it: its head, the bio, pictures and videos, with the author's colour on lines only. */
  function preview(info: Info, page: Page): HTMLElement {
    const who = [info.author && t("publish.previewBy", { name: info.author }),
      info.login && info.login.toLowerCase() !== info.author.toLowerCase() && t("publish.previewPublished", { name: info.login }),
      t("publish.previewVersion", { version: info.version })].filter(Boolean).join(" · ");
    const part = (title: string, ...children: HTMLElement[]) => h("section.sheet-part", {}, h("h4", {}, title), ...children);
    const sheet = h("div.sheet", {},
      h("div.sheet-head", {},
        picture ? h("img.sheet-face", { src: picture, alt: "" }) : h("span.sheet-face", {}, icon("image")),
        h("h3", {}, info.name),
        h("p.sheet-who", {}, who),
        info.description ? h("p", {}, info.description) : null,
        h("p.sheet-links", {}, h("span", {}, t("publish.previewHow")), page.repository ? h("span", {}, t("publish.previewSource")) : null)),
      page.bio ? part(t("publish.previewAbout"), ...paragraphs(page.bio)) : null,
      page.shots.length ? part(t("publish.previewPictures"),
        h("ul.sheet-shots", {}, ...page.shots.map((file, at) => h("li", {}, h("img", { src: shots.get(file)?.url, alt: t("publish.picture", { number: at + 1 }) }))))) : null,
      page.videos.length ? part(t("publish.previewVideos"),
        h("ul.sheet-videos", {}, ...page.videos.map((_, at) => h("li", {}, icon("play"), t("publish.previewVideo", { number: at + 1 }))))) : null,
      page.repository ? part("GitHub", h("p.note", {}, t("publish.previewReadme"))) : null);
    sheet.style.setProperty("--accent", page.accent ?? SITE_COLOUR);
    return sheet;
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
        : h("p.note", {}, t(changes ? "publish.changesNothing" : "publish.changesUnknown"))),
      pageFields(info),
      info.page ? group(t("publish.preview"), preview(info, info.page)) : null);
    // Both are the mod's, the same with each of its versions.
    const github = versions?.[0]?.github_error;
    const pageState = versions?.[0]?.page_state;
    const notTaken = pageState === "rejected" || pageState === "hidden";
    // The server also gives the old reason with a hidden page that waits again.
    const why = notTaken ? versions?.[0]?.page_reason : null;
    const hasPage = !!info.page && app.project.files.some((f) => f.file.toLowerCase() === "page.toml");
    fill(panel,
      group(t("publish.workshop"),
        fact(t("publish.account"), info.login ?? t("publish.nobody")),
        progress ? doing(progress) : buttons(
          button(t("publish.send"), () => void send(), { kind: "main", icon: "upload", key: "send", disabled: !check?.ready || checking }),
          button(t("publish.updatePage"), () => void updatePage(), { icon: "upload", key: "update-page", disabled: !hasPage }),
          info.login ? button(t("publish.signOut"), () => void signOut(), { key: "sign-out" }) : button(t("publish.signIn"), () => void signIn(), { key: "sign-in" })),
        h("p.note", {}, t("publish.gate"))),
      group(t("publish.sent"),
        offline ? h("p.wrong", {}, offline) : null,
        ...(versions?.length
          ? versions.map(version)
          : [h("p.note", {}, t(info.login ? "publish.sentNone" : "publish.sentSignIn"))]),
        github ? h("p.wrong", {}, githubSaid(github)) : null,
        pageState && has(`publish.pageState.${pageState}`)
          ? h("p", { class: notTaken ? "wrong" : "note" }, t(`publish.pageState.${pageState}`), why ? ` ${why}` : "")
          : null,
        pageState === "rejected" ? h("p.note", {}, t("publish.pageAgain")) : null));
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
      for (const shot of shots.values()) URL.revokeObjectURL(shot.url);
    },
  };
}

export const publish: Area = { id: "publish", icon: "upload", open };
