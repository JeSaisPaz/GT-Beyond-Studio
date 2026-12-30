// The window: tabs of the areas, their tools, project tree, view, properties, history. What an area shows is its own.

import type { App, Area, OpenArea, Project, Selection } from "./app.js";
import { areas } from "./areas/index.js";
import { bytes, call, choose, native, onDrop, onNative, type Problem, type Reply } from "./bridge.js";
import { fill, h, icon } from "./dom.js";
import { problemText, setLanguage, systemLanguage, t, type Lang } from "./i18n.js";
import { settingsDialog, type Settings } from "./shell/settings.js";
import { startPage } from "./shell/start.js";
import { historyBar } from "./shell/history.js";
import { mayLeave, unsavedIn } from "./shell/leave.js";
import { drawTree } from "./shell/tree.js";
import { lookForUpdate } from "./shell/update.js";

/** How often the window looks whether somebody else changed the project: an assistant, Blender, an editor. */
const LOOK_EVERY = 1500;

let project: Project | null = null;
let selection: Selection | null = null;
let area: Area = areas[0]!;
const open = new Map<string, { area: OpenArea; view: HTMLElement; properties: HTMLElement }>();

const openAreas = (): OpenArea[] => [...open.values()].map((one) => one.area);
/** Whether the window was told to ask before it closes. */
let asksFirst = false;

const tabs = h("nav.tabs", { "aria-label": "areas" });
const title = h("span.project-name");
const actions = h("div.actions");
const tools = h("div.tools", { role: "toolbar" });
const tree = h("aside.tree");
const views = h("section.views");
const panels = h("aside.properties");
const problems = h("div.problems", { role: "alert", hidden: true });
const status = h("span.status", { role: "status" });
const history = historyBar({ go: goTo });
const page = h("div.workbench", {},
  h("header.top", {}, h("img.logo", { src: "/icons/logo.svg", alt: "GT Beyond" }), h("span.studio", {}, "Studio"), tabs, title, actions),
  tools,
  h("main", {}, tree, views, panels),
  problems,
  h("footer", {}, history.element, status));

const app: App = {
  get project() {
    if (!project) throw new Error("no project is open");
    return project;
  },
  selected: (id) => (selection?.area === id ? selection.id : null),
  select(id, what) {
    selection = what === null ? null : { area: id, id: what };
    if (id !== area.id && what !== null) return show(areas.find((a) => a.id === id)!);
    update();
  },
  async run<T>(name: string, fields: object = {}) {
    const reply = await call<T>(name, fields);
    if (!reply.ok) {
      showProblems(reply.problems);
      return null;
    }
    showProblems((reply.value as { problems?: Problem[] } | null)?.problems ?? []);
    await reload();
    return reply.value ?? null;
  },
  set: (file, key, value) => app.run("set", { file, key, value }),
  ask: call,
  bytes,
  choose,
  problems: showProblems,
  say: (text) => (status.textContent = text),
  refresh: draw,
};

function showProblems(all: Problem[]): void {
  problems.hidden = all.length === 0;
  fill(problems,
    h("ul", {}, ...all.slice(0, 50).map((p) => h(`li.${p.severity ?? "error"}`, {},
      icon({ error: "circle-alert", warning: "triangle-alert", good: "check" }[p.severity ?? "error"]),
      h("span", {}, problemText(p)),
      p.file ? h("em", {}, p.file + (p.line ? `:${p.line}` : "")) : null))),
    h("button.plain", { type: "button", title: t("close"), onclick: () => showProblems([]) }, icon("x")));
}

/** Reads the project again and draws what depends on it. */
async function reload(): Promise<void> {
  const reply = await call<Project>("project_info");
  if (!reply.ok || !reply.value) return showProblems(reply.problems);
  project = reply.value;
  update();
  void history.update();
  void lookAhead();
}

/** What the tree shows of areas that were not opened yet. */
async function lookAhead(): Promise<void> {
  const folder = project?.folder;
  await Promise.all(areas.map((one) => (open.has(one.id) ? undefined : one.look?.(app))));
  if (project?.folder === folder) draw();
}

function update(): void {
  draw();
  open.get(area.id)?.area.update();
}

function draw(): void {
  const unsaved = unsavedIn(openAreas()).length > 0;
  if (unsaved !== asksFirst) {
    asksFirst = unsaved;
    void native("ask_before_closing", { ask: unsaved }).catch(() => {}); // a browser has no such window
  }
  if (!project) return;
  title.textContent = project.manifest?.name ?? project.id;
  title.title = project.folder;
  fill(actions,
    action("undo-2", "undo", "Ctrl+Z", !project.can_undo, () => void app.run("undo")),
    action("redo-2", "redo", "Ctrl+Y", !project.can_redo, () => void app.run("redo")),
    action("settings", "settings", "", false, () => void openSettings()),
    action("x", "closeProject", "", false, () => void closeProject()));
  fill(tabs, ...areas.map((a) => {
    const label = t(`${a.id}.title`);
    return h("button.tab", {
      type: "button", "aria-current": a === area ? "page" : undefined, "data-area": a.id,
      title: label, "aria-label": label, onclick: () => show(a),
    }, icon(a.icon), h("span.tab-label", {}, label));
  }));
  fitTabs();
  fill(tools, ...(open.get(area.id)?.area.tools() ?? []).map((tool) => h(`button.tool${tool.apart ? ".apart" : ""}`, {
    type: "button", "data-tool": tool.id, "data-key": `tool.${tool.id}`, "aria-pressed": tool.on === undefined ? undefined : String(tool.on), disabled: tool.disabled, onclick: tool.run,
  }, icon(tool.icon), h("span", {}, tool.label))));
  fill(tree, ...drawTree(app, areas, selection, update));
}

/** Words on every tab as long as the mod's name keeps some room; how much they need depends on the language. */
function fitTabs(): void {
  tabs.classList.remove("short");
  tabs.classList.toggle("short", title.offsetWidth < 100);
}
addEventListener("resize", fitTabs);
void document.fonts.ready.then(fitTabs);

function action(name: string, key: string, keys: string, disabled: boolean, run: () => void): HTMLElement {
  const label = t(key) + (keys ? ` (${keys})` : "");
  return h("button.plain", { type: "button", title: label, "aria-label": label, disabled, "data-action": key, onclick: run }, icon(name));
}

function show(next: Area): void {
  area = next;
  let shown = open.get(area.id);
  if (!shown) {
    const view = h("div.view", { "data-area": area.id });
    const properties = h("div.panel", { "data-area": area.id });
    views.append(view);
    panels.append(properties);
    shown = { view, properties, area: area.open(app, view, properties) };
    open.set(area.id, shown);
  }
  for (const [id, one] of open) one.view.hidden = one.properties.hidden = id !== area.id;
  update();
}

/** Takes steps back or makes them again until `number` is the last one in effect. */
async function goTo(number: number, at: number): Promise<void> {
  const back = number < at;
  // Taking back a change from outside is a step too and leaves the number as it is.
  while (back ? at > number : at < number) {
    const reply = await call<{ at: number }>(back ? "undo" : "redo");
    if (!reply.ok || !reply.value) {
      showProblems(reply.problems);
      break;
    }
    at = reply.value.at;
  }
  await reload();
}

async function closeProject(): Promise<void> {
  if (!(await mayLeave(openAreas()))) return;
  await call("close_project");
  for (const one of open.values()) {
    one.area.close?.();
    one.view.remove();
    one.properties.remove();
  }
  open.clear();
  project = selection = null;
  draw();
  showProblems([]);
  await start();
}

async function begin(reply: Reply<Project>): Promise<boolean> {
  if (!reply.ok || !reply.value) return false;
  project = reply.value;
  document.body.replaceChildren(page);
  show(areas[0]!);
  void history.update();
  void lookAhead();
  return true;
}

async function openSettings(): Promise<void> {
  const before = (await call<Settings>("read_settings")).value;
  await settingsDialog();
  const after = (await call<Settings>("read_settings")).value;
  if (before?.language !== after?.language) {
    await useLanguage(after ?? {});
    if (project) return void reload();
    await start();
  }
}

const useLanguage = (settings: Settings): Promise<void> =>
  setLanguage((settings.language as Lang | null) ?? systemLanguage(), ["texts", ...areas.map((a) => `areas/${a.id}/texts`)]);

async function start(): Promise<void> {
  document.body.replaceChildren(await startPage({ begin, settings: openSettings }));
}

document.addEventListener("keydown", (event) => {
  // Where the page is a browser's, these would load it anew and lose what is not saved.
  if (event.key === "F5" || (event.ctrlKey && event.key.toLowerCase() === "r")) event.preventDefault();
  // In a field the keys undo what was typed.
  const typing = "input:not([type=checkbox], [type=range], [type=color]), textarea, [contenteditable]";
  if (!project || (event.target as HTMLElement).closest(typing)) return;
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
  const key = event.key.toLowerCase();
  if (key === "z" || key === "y") {
    event.preventDefault();
    void app.run(key === "y" || event.shiftKey ? "redo" : "undo");
  }
});

onNative("close-asked", () => void mayLeave(openAreas()).then((may) => may && native("close_window")));

onDrop((paths) => {
  if (project) area.drop?.(app, paths);
});

setInterval(() => {
  if (!project || document.hidden) return;
  void call<string>("project_revision").then((reply) => {
    if (reply.ok && project && reply.value !== project.revision) return reload();
  });
}, LOOK_EVERY);

const settings = (await call<Settings>("read_settings")).value ?? {};
await useLanguage(settings);
// A project given at the start (`gt-studio <folder>`) is open already.
if (!(await begin(await call<Project>("project_info")))) await start();
void lookForUpdate(() => mayLeave(openAreas()));
