// Scripts: the editor, its language service, the debugger without the game, and the versions of the project.

import type { App, Area, OpenArea, Tool, TreeNode } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { fill, h, icon } from "../../dom.js";
import { button, buttons, fact, group } from "../../fields.js";
import { language, t } from "../../i18n.js";
import { idFrom } from "../../ids.js";
import { ScriptEditor } from "./editor.js";
import {
  byteToUnit,
  dateText,
  lineDiff,
  scriptName,
  snapshotPreview,
  type BlameLine,
  type EventField,
  type EventInfo,
  type FireOutcome,
  type NamedValue,
  type ObjectValue,
  type PointView,
  type Snapshot,
  type Span,
  type StackFrame,
  type StateSnapshot,
  type ValuesSnapshot,
  type Version,
} from "./model.js";

interface Doc {
  file: string;
  editor: ScriptEditor;
  wrapper: HTMLElement;
  savedText: string;
  dirty: boolean;
  diskSize: number;
  diskModified: number;
  conflict: { size: number; modified: number } | null;
  gone: boolean;
  moving: boolean;
  saving: boolean;
  reloading: boolean;
  quiet: boolean;
}

interface Live {
  docs: Map<string, Doc>;
  wrong: Set<string>;
  active: () => string | null;
}

let live: Live | null = null;

const SCRIPT_TEMPLATE = "export function main(): void {\n}\n";

function tree(app: App): TreeNode[] {
  const scripts = app.project.files.filter((entry) => entry.file.startsWith("scripts/") && entry.file.endsWith(".ts"));
  return [
    {
      id: "",
      label: t("scripts.title"),
      icon: "file-code",
      children: scripts.map((entry) => {
        const doc = live?.docs.get(entry.file);
        return {
          id: entry.file,
          label: scriptName(entry.file),
          icon: "file-code",
          note: doc?.dirty ? t("scripts.notSaved") : undefined,
          wrong: live?.wrong.has(entry.file) ?? false,
        };
      }),
    },
  ];
}

function problemText(problem: Problem | undefined): string {
  if (!problem) return "";
  switch (problem.code) {
    case "E_NOTHING_TO_SAVE":
      return t("scripts.nothingToSave");
    case "E_VALUE":
      return t("scripts.needMessage");
    case "E_GIT_NOT_FOUND":
      return t("scripts.gitMissing");
    case "E_NOTHING_RENAME":
      return t("scripts.nothingRename");
    case "E_RENAME_LIBRARY":
      return t("scripts.renewLibrary");
    case "E_NO_DEBUG":
      return t("scripts.noDebug");
    default:
      return problem.message;
  }
}

function open(app: App, holder: HTMLElement, panel: HTMLElement): OpenArea {
  const docs = new Map<string, Doc>();
  let activeFile: string | null = null;
  let page: "problems" | "debugger" | "history" = "problems";
  let pointsByFile = new Map<string, number[]>();
  let currentLanguage = language();
  let disposed = false;
  let absorbing = false;

  const head = (key: string) => h("h3.panel-head", {}, h("span", { "data-i18n": key }, t(key)));

  // ---- Elements of the screen ----
  const tabBar = h("div.editor-tabs", { role: "tablist" });
  const notice = h("div.notice", { hidden: true });
  const editorHead = h("div.editor-head", {}, tabBar, notice);
  const editorHost = h("div.editor-host");
  const editorStage = h("div.editor-stage", {}, editorHost);
  const emptyBox = h("div.empty.scripts-empty", { hidden: true });
  const pageNav = h("nav.panel-tabs", { role: "tablist", "aria-label": t("scripts.pages") });
  const pagesBox = h("div.panel-pages");
  const bottomBox = h("div.bottom-panel", {}, pageNav, pagesBox);
  const root = h("div.scripts-root", {}, editorHead, editorStage, emptyBox, bottomBox);
  holder.append(root);

  // Problems page
  const problemsList = h("ul.problems-list");
  const problemsNote = h("p.note.problems-note");
  const problemsPage = h("div.panel-page.problems-page", {}, problemsList, problemsNote);

  // Debugger page
  const debugStatus = h("span.debug-status");
  const debugNote = h("span.debug-note");
  const runButton = button(t("scripts.run"), () => void runDebug(), { icon: "play", key: "run" });
  const pauseButton = button(t("scripts.pause"), () => void pauseDebug(), { icon: "pause", key: "pause" });
  const overButton = button(t("scripts.stepOver"), () => void stepDebug("over"), { icon: "step-over", key: "step-over" });
  const intoButton = button(t("scripts.stepInto"), () => void stepDebug("into"), { icon: "step-into", key: "step-into" });
  const outButton = button(t("scripts.stepOut"), () => void stepDebug("out"), { icon: "step-out", key: "step-out" });
  const stopButton = button(t("scripts.stop"), () => void stopDebug(), { icon: "square", key: "stop" });
  const stackBox = h("div.stack-box");
  const valuesBox = h("div.values-box");
  const eventListBox = h("div.event-list-box", { role: "listbox", "aria-label": t("scripts.events") });
  const eventForm = h("form.event-form", {
    onsubmit: (event: Event) => {
      event.preventDefault();
      void fireEvent();
    },
  });
  const outputBox = h("pre.output-box", { tabindex: 0 });
  const debugPage = h(
    "div.panel-page.debugger-page",
    {},
    h(
      "div.debug-bar",
      {},
      buttons(runButton, pauseButton, overButton, intoButton, outButton, stopButton),
      debugStatus,
      debugNote,
    ),
    h(
      "div.debug-cols",
      {},
      h(
        "section.debug-col.debug-stack",
        {},
        head("scripts.callStack"),
        stackBox,
        head("scripts.values"),
        valuesBox,
      ),
      h(
        "section.debug-col.debug-events",
        {},
        head("scripts.events"),
        eventListBox,
        eventForm,
      ),
      h(
        "section.debug-col.debug-output",
        {},
        head("scripts.output"),
        outputBox,
      ),
    ),
  );

  // History page
  const versionMessageInput = h("input", {
    "data-key": "versionMessage",
    type: "text",
    spellcheck: "false",
    placeholder: t("scripts.versionPlaceholder"),
  });
  const saveVersionButton = h("button.small", { type: "submit", "data-key": "saveVersion" }, icon("download"), t("scripts.saveVersion"));
  const saveVersionForm = h(
    "form.version-save",
    {
      onsubmit: (event: Event) => {
        event.preventDefault();
        void saveVersion();
      },
    },
    versionMessageInput,
    saveVersionButton,
  );
  versionMessageInput.addEventListener("input", () => {
    history.message = versionMessageInput.value;
  });
  const versionList = h("ol.version-list");
  const historyNote = h("p.note.history-note");
  const thenTitle = h("span.compare-title");
  const nowTitle = h("span.compare-title");
  const bringBackButton = button(t("scripts.bringBack"), () => void bringBack(), { icon: "undo-2", key: "bringBack" });
  const compareGrid = h("div.compare-grid");
  const blameBox = h("div.blame-box");
  const textButtons: [HTMLElement, string][] = [
    [runButton, "scripts.run"],
    [pauseButton, "scripts.pause"],
    [overButton, "scripts.stepOver"],
    [intoButton, "scripts.stepInto"],
    [outButton, "scripts.stepOut"],
    [stopButton, "scripts.stop"],
    [bringBackButton, "scripts.bringBack"],
    [saveVersionButton, "scripts.saveVersion"],
  ];
  const historyPage = h(
    "div.panel-page.history-page",
    {},
    h(
      "aside.history-versions",
      {},
      saveVersionForm,
      historyNote,
      versionList,
    ),
    h(
      "div.history-right",
      {},
      h(
        "section.history-compare",
        {},
        h("div.compare-bar", {}, thenTitle, nowTitle, bringBackButton),
        compareGrid,
      ),
      h(
        "section.history-blame",
        {},
        head("scripts.blame"),
        blameBox,
      ),
    ),
  );

  pagesBox.append(problemsPage, debugPage, historyPage);

  // ---- Shared state ----
  live = { docs, wrong: new Set(), active: () => activeFile };
  const problemsState: { list: Problem[]; note: string } = { list: [], note: "" };
  let propsLines: HTMLElement | null = null;
  let propsState: HTMLElement | null = null;
  const search = { find: "", replace: "", note: "" };
  let diagTimer = 0;
  let diagToken = 0;
  let diagRunning = false;
  let diagAgain = false;
  let compareTimer = 0;
  let compareToken = 0;
  let blameToken = 0;
  let versionsToken = 0;
  let initialised = false;
  let pageButtons: Record<"problems" | "debugger" | "history", HTMLButtonElement> = {
    problems: h("button.panel-tab", { type: "button", role: "tab", "data-page": "problems", onclick: () => setPage("problems") }, icon("circle-alert"), t("scripts.problems")),
    debugger: h("button.panel-tab", { type: "button", role: "tab", "data-page": "debugger", onclick: () => setPage("debugger") }, icon("play"), t("scripts.debugger")),
    history: h("button.panel-tab", { type: "button", role: "tab", "data-page": "history", onclick: () => setPage("history") }, icon("history"), t("scripts.history")),
  };
  pageNav.append(pageButtons.problems, pageButtons.debugger, pageButtons.history);

  const debug = {
    state: null as StateSnapshot | null,
    frame: -1,
    deep: new Map<number, { fields: NamedValue[]; items: Snapshot[]; entries: { key: Snapshot; value: Snapshot }[]; truncated: boolean }>(),
    expanded: new Set<number>(),
    fetching: new Set<number>(),
    events: [] as EventInfo[],
    event: "",
    values: {} as Record<string, Record<string, string | boolean>>,
    busy: null as null | "run" | "fire" | "step",
    token: 0,
    note: "",
    error: "",
  };

  const history = {
    versions: [] as Version[],
    selected: null as string | null,
    message: "",
    note: "",
    loaded: false,
  };

  function scripts(): string[] {
    return app.project.files.filter((entry) => entry.file.startsWith("scripts/") && entry.file.endsWith(".ts")).map((entry) => entry.file);
  }

  function activeDoc(): Doc | null {
    return activeFile ? docs.get(activeFile) ?? null : null;
  }

  function entryOf(file: string) {
    return app.project.files.find((entry) => entry.file === file);
  }

  // ---- Tabs and documents ----
  function updateTabClasses(): void {
    fill(
      tabBar,
      ...[...docs.values()].map((doc) => {
        const label = h(
          "button.tab-file",
          {
            type: "button",
            role: "tab",
            "aria-selected": String(doc.file === activeFile),
            "data-key": `tab:${doc.file}`,
            onclick: () => {
              app.select("scripts", doc.file);
              doc.editor.focus();
            },
          },
          icon("file-code"),
          h("span.tab-name", {}, scriptName(doc.file)),
          doc.dirty ? h("span.dot", { title: t("scripts.notSaved") }) : null,
          doc.conflict ? h("span.dot.conflict-dot", { title: t("scripts.externalTitle") }) : null,
        );
        label.classList.add(...doc.file === activeFile ? ["active"] : []);
        const close = h(
          "button.tab-close",
          {
            type: "button",
            title: t("scripts.closeTab"),
            "aria-label": t("scripts.closeTab"),
            onclick: (event: MouseEvent) => {
              event.stopPropagation();
              void closeDoc(doc);
            },
          },
          icon("x"),
        );
        return h("div.tab-entry", { "aria-current": doc.file === activeFile ? "page" : undefined }, label, close);
      }),
    );
  }

  function markDirty(doc: Doc, dirty: boolean): void {
    if (doc.dirty === dirty) return;
    doc.dirty = dirty;
    updateTabClasses();
    updatePropsFacts(doc);
    app.refresh();
  }

  function createDoc(file: string, text: string, entry: { size: number; modified: number } | undefined): Doc {
    const host = h("div.editor-host");
    const signature = h("div.signature", { hidden: true });
    const wrapper = h("div.editor-pane", { hidden: true }, host, signature);
    editorStage.append(wrapper);
    const doc: Doc = {
      file,
      editor: null as unknown as ScriptEditor,
      wrapper,
      savedText: text,
      dirty: false,
      diskSize: entry?.size ?? 0,
      diskModified: entry?.modified ?? 0,
      conflict: null,
      gone: false,
      moving: false,
      saving: false,
      reloading: false,
      quiet: false,
    };
    doc.editor = new ScriptEditor({
      app,
      file,
      text,
      host,
      signature,
      hooks: {
        changed: () => {
          if (doc.quiet) return;
          markDirty(doc, doc.editor.text() !== doc.savedText);
          scheduleDiagnostics();
          if (page === "history") scheduleCompare();
          updatePropsFacts(doc);
        },
        save: () => void saveDoc(doc),
        rename: () => void openRenameSymbolDialog(doc),
        definition: () => void goToDefinition(doc),
        toggleBreak: (line) => {
          if (activeFile !== doc.file) app.select("scripts", doc.file);
          void toggleBreakpoint(doc.file, line);
        },
      },
    });
    doc.editor.setBreakpoints(pointsByFile.get(file) ?? []);
    docs.set(file, doc);
    return doc;
  }

  async function openFile(file: string, focus = false): Promise<Doc | null> {
    const existing = docs.get(file);
    if (existing) return existing;
    const entry = entryOf(file);
    if (!entry) return null;
    const reply = await app.ask<string>("read_file", { file });
    if (!reply.ok || typeof reply.value !== "string") return null;
    if (docs.has(file)) return docs.get(file) ?? null;
    const doc = createDoc(file, reply.value, entry);
    return focus ? (doc.editor.focus(), doc) : doc;
  }

  function activate(file: string, focus: boolean): void {
    const doc = docs.get(file);
    if (!doc) return;
    if (activeFile !== file) {
      activeFile = file;
      for (const one of docs.values()) one.wrapper.hidden = one.file !== file;
      updateTabClasses();
      renderProperties();
      applyExecLineToDocs();
      renderProblems();
      if (page === "history") {
        scheduleCompare(0);
        void refreshBlame();
      }
      renderNotice();
      scheduleDiagnostics(10);
    }
    if (focus) doc.editor.focus();
  }

  async function selectFile(file: string, focus = true, line?: number, column?: number): Promise<void> {
    const doc = await openFile(file, focus);
    if (!doc) return;
    if (activeFile !== file) {
      activate(file, focus);
      for (const one of docs.values()) one.wrapper.hidden = one.file !== file;
    } else if (focus) doc.editor.focus();
    if (line !== undefined) doc.editor.goto(line, column ?? 1);
    app.select("scripts", file);
  }

  async function closeDoc(doc: Doc): Promise<void> {
    if (doc.dirty) {
      const ok = await confirmDialog(t("scripts.closeUnsaved", { name: scriptName(doc.file) }), t("scripts.close"));
      if (!ok) return;
    }
    doc.editor.destroy();
    doc.wrapper.remove();
    docs.delete(doc.file);
    if (activeFile === doc.file) {
      const next = docs.values().next();
      if (!next.done) {
        activeFile = next.value.file;
        next.value.wrapper.hidden = false;
      } else {
        activeFile = null;
        const first = scripts()[0];
        if (first) void selectFile(first, false);
      }
    }
    updateTabClasses();
    renderProperties();
    renderNotice();
    renderProblems();
    app.refresh();
    if (!docs.size && !scripts().length) renderEmpty();
  }

  async function reloadDocNow(doc: Doc): Promise<void> {
    if (doc.reloading) return;
    doc.reloading = true;
    const reply = await app.ask<string>("read_file", { file: doc.file });
    doc.reloading = false;
    if (!reply.ok || typeof reply.value !== "string") return;
    // Typed while it was read: that stays, and the notice asks which one shall count.
    if (doc.dirty) return syncProject();
    const text = reply.value;
    doc.quiet = true;
    doc.editor.setText(text, true);
    doc.quiet = false;
    doc.savedText = text;
    doc.conflict = null;
    doc.gone = false;
    const entry = entryOf(doc.file);
    if (entry) {
      doc.diskSize = entry.size;
      doc.diskModified = entry.modified;
    }
    updateTabClasses();
    updatePropsFacts(doc);
    renderNotice();
    scheduleDiagnostics(10);
  }

  async function saveDoc(doc: Doc): Promise<boolean> {
    if (doc.saving) return false;
    const text = doc.editor.text();
    app.say(t("scripts.saving"));
    doc.saving = true;
    const done = await app.run("write_file", { file: doc.file, text });
    doc.saving = false;
    app.say("");
    if (!done) return false;
    doc.savedText = text;
    // Not what was typed since.
    doc.dirty = doc.editor.text() !== text;
    doc.conflict = null;
    const entry = entryOf(doc.file);
    if (entry) {
      doc.diskSize = entry.size;
      doc.diskModified = entry.modified;
    }
    updateTabClasses();
    updatePropsFacts(doc);
    renderNotice();
    app.refresh();
    void app.ask("lang_reload").then(() => scheduleDiagnostics(10));
    if (page === "history") scheduleCompare(0);
    return true;
  }

  /** Saves until the file holds what the editor shows; false when that does not work. */
  async function saveAll(doc: Doc): Promise<boolean> {
    while (doc.dirty || doc.saving) {
      if (doc.saving) await new Promise((next) => window.setTimeout(next, 30));
      else if (!(await saveDoc(doc))) return false;
    }
    return true;
  }

  function syncProject(): void {
    if (absorbing) return;
    for (const doc of docs.values()) {
      if (doc.saving || doc.moving) continue;
      const entry = entryOf(doc.file);
      if (!entry) {
        if (!doc.gone) {
          doc.gone = true;
          doc.conflict = { size: 0, modified: 0 };
          updateTabClasses();
          renderNotice();
        }
        continue;
      }
      if (entry.size === doc.diskSize && entry.modified === doc.diskModified) continue;
      if (doc.dirty) {
        if (!doc.conflict || doc.conflict.size !== entry.size || doc.conflict.modified !== entry.modified) {
          doc.conflict = { size: entry.size, modified: entry.modified };
          updateTabClasses();
          renderNotice();
        }
      } else {
        void reloadDocNow(doc);
      }
    }
  }

  async function takeExternal(doc: Doc): Promise<void> {
    const entry = entryOf(doc.file);
    const reply = await app.ask<string>("read_file", { file: doc.file });
    if (!reply.ok || typeof reply.value !== "string") return;
    const text = reply.value;
    doc.quiet = true;
    doc.editor.setText(text, true);
    doc.quiet = false;
    doc.savedText = text;
    doc.dirty = false;
    doc.conflict = null;
    doc.gone = false;
    if (entry) {
      doc.diskSize = entry.size;
      doc.diskModified = entry.modified;
    }
    updateTabClasses();
    updatePropsFacts(doc);
    renderNotice();
    app.refresh();
    void app.ask("lang_reload").then(() => scheduleDiagnostics(10));
    if (page === "history") scheduleCompare(0);
  }

  function keepMine(doc: Doc): void {
    const entry = entryOf(doc.file);
    if (entry) {
      doc.diskSize = entry.size;
      doc.diskModified = entry.modified;
    }
    doc.conflict = null;
    updateTabClasses();
    renderNotice();
  }

  function renderNotice(): void {
    const doc = activeDoc();
    if (!doc || !doc.conflict) {
      notice.hidden = true;
      return;
    }
    notice.hidden = false;
    const gone = doc.gone || !entryOf(doc.file);
    notice.replaceChildren(
      h("span", {}, t(gone ? "scripts.externalGone" : "scripts.externalTitle")),
      h(
        "div.buttons",
        {},
        gone
          ? button(t("scripts.closeTab"), () => void closeDoc(doc))
          : button(t("scripts.externalTake"), () => void takeExternal(doc)),
        gone ? null : button(t("scripts.externalKeep"), () => keepMine(doc)),
      ),
    );
  }

  function renderEmpty(): void {
    const none = scripts().length === 0;
    emptyBox.hidden = !none;
    editorHead.hidden = none;
    editorStage.hidden = none;
    bottomBox.hidden = none;
    if (!none) return;
    fill(
      emptyBox,
      h("p", {}, t("scripts.empty")),
      button(t("scripts.newScript"), () => openNewDialog(), { kind: "main", icon: "plus" }),
    );
  }

  // ---- Dialogs ----
  function dialogForm(title: string, label: string, initial: string, confirm: string): Promise<string | null> {
    return new Promise((resolve) => {
      let settled = false;
      const field = h("input", {
        "data-key": "dialog-name",
        type: "text",
        spellcheck: "false",
        value: initial,
      });
      const wrong = h("p.wrong", { hidden: true });
      const dialog = h(
        "dialog.scripts-dialog",
        {},
        h(
          "form",
          {
            onsubmit: (event: Event) => {
              event.preventDefault();
              const value = idFrom(field.value, "script", "_", 48);
              if (!value) {
                wrong.textContent = t("scripts.nameNeeded");
                wrong.hidden = false;
                return;
              }
              settled = true;
              dialog.close();
              resolve(value);
            },
          },
          h("h2", {}, icon("file-code"), title),
          h("label.field", {}, h("span", {}, label), field),
          wrong,
          buttons(h("button.main", { type: "submit", "data-key": "ok" }, confirm), button(t("cancel"), () => dialog.close())),
        ),
      );
      dialog.addEventListener(
        "close",
        () => {
          dialog.remove();
          if (!settled) resolve(null);
        },
        { once: true },
      );
      document.body.append(dialog);
      dialog.showModal();
      field.focus();
      field.select();
    });
  }

  function confirmDialog(text: string, confirm: string): Promise<boolean> {
    return new Promise((resolve) => {
      let settled = false;
      const dialog = h(
        "dialog.scripts-dialog",
        {},
        h(
          "form",
          {
            onsubmit: (event: Event) => {
              event.preventDefault();
              settled = true;
              dialog.close();
              resolve(true);
            },
          },
          h("p.dialog-text", {}, text),
          buttons(h("button.main", { type: "submit", "data-key": "ok" }, confirm), button(t("cancel"), () => dialog.close())),
        ),
      );
      dialog.addEventListener(
        "close",
        () => {
          dialog.remove();
          if (!settled) resolve(false);
        },
        { once: true },
      );
      document.body.append(dialog);
      dialog.showModal();
    });
  }

  async function openNewDialog(): Promise<void> {
    const name = await dialogForm(t("scripts.newScript"), t("scripts.scriptName"), "new_script", t("scripts.make"));
    if (!name) return;
    const file = `scripts/${name}.ts`;
    if (entryOf(file)) {
      app.say(t("scripts.nameTaken"));
      return;
    }
    const done = await app.run("write_file", { file, text: SCRIPT_TEMPLATE });
    if (!done) return;
    await selectFile(file, true);
  }

  async function openRenameDialog(doc: Doc): Promise<void> {
    const name = await dialogForm(t("scripts.renameTitle"), t("scripts.scriptName"), scriptName(doc.file), t("scripts.rename"));
    if (!name) return;
    const target = `scripts/${name}.ts`;
    if (target === doc.file) return;
    if (entryOf(target)) {
      app.say(t("scripts.nameTaken"));
      return;
    }
    if (!(await saveAll(doc))) return;
    doc.moving = true;
    const done = await app.run("rename", { file: doc.file, to: target });
    if (!done) {
      doc.moving = false;
      return;
    }
    const old = doc.file;
    docs.delete(old);
    doc.file = target;
    doc.editor.setFile(target);
    doc.moving = false;
    const entry = entryOf(target);
    if (entry) {
      doc.diskSize = entry.size;
      doc.diskModified = entry.modified;
    }
    docs.set(target, doc);
    if (activeFile === old) activeFile = target;
    updateTabClasses();
    renderProperties();
    for (const one of docs.values()) one.wrapper.hidden = one.file !== activeFile;
    app.select("scripts", target);
    void app.ask("lang_reload").then(() => scheduleDiagnostics(10));
    if (page === "history") {
      scheduleCompare(0);
      void refreshBlame();
    }
  }

  async function openRenameSymbolDialog(doc: Doc): Promise<void> {
    const at = doc.editor.position();
    const field = h("input", {
      "data-key": "symbol-name",
      type: "text",
      spellcheck: "false",
      placeholder: doc.editor.text().split("\n")[at.line - 1]?.slice(Math.max(0, at.column - 1)).match(/^[A-Za-z0-9_$]*/)?.[0] ?? "",
    });
    const wrong = h("p.wrong", { hidden: true });
    let working = false;
    const dialog = h(
      "dialog.scripts-dialog",
      {},
      h(
        "form",
        {
          onsubmit: (event: Event) => {
            event.preventDefault();
            void (async () => {
              if (working) return;
              const name = field.value.trim();
              if (!name || /[\r\n]/.test(name) || name.length > 256) {
                wrong.textContent = t("scripts.nameNeeded");
                wrong.hidden = false;
                return;
              }
              wrong.hidden = true;
              working = true;
              for (const one of docs.values()) {
                if (!(await saveAll(one))) {
                  working = false;
                  return;
                }
              }
              absorbing = true;
              const done = await app.run("lang_rename", {
                file: doc.file,
                text: doc.editor.text(),
                line: at.line,
                column: at.column,
                new_name: name,
              });
              absorbing = false;
              working = false;
              if (!done) {
                wrong.textContent = t("scripts.nothingRename");
                wrong.hidden = false;
                return;
              }
              dialog.close();
              for (const one of docs.values()) {
                if (entryOf(one.file)) await reloadDocNow(one);
              }
              app.select("scripts", doc.file);
              app.refresh();
              scheduleDiagnostics(10);
            })();
          },
        },
        h("h2", {}, icon("pencil"), t("scripts.rename")),
        h("label.field", {}, h("span", {}, t("scripts.newName")), field),
        wrong,
        buttons(h("button.main", { type: "submit", "data-key": "ok" }, t("scripts.rename")), button(t("cancel"), () => dialog.close())),
      ),
    );
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
    field.focus();
  }

  async function removeDoc(doc: Doc): Promise<void> {
    const ok = await confirmDialog(t("scripts.removeAsk", { name: scriptName(doc.file) }), t("scripts.remove"));
    if (!ok) return;
    doc.moving = true;
    const done = await app.run("remove", { file: doc.file });
    if (!done) {
      doc.moving = false;
      return;
    }
    doc.editor.destroy();
    doc.wrapper.remove();
    docs.delete(doc.file);
    if (activeFile === doc.file) activeFile = null;
    updateTabClasses();
    renderProperties();
    renderNotice();
    renderEmpty();
    if (activeFile) activate(activeFile, false);
    else {
      const next = scripts()[0];
      if (next) void selectFile(next, false);
    }
    app.refresh();
  }

  // ---- Properties panel ----

  function renderProperties(): void {
    const doc = activeDoc();
    if (!doc) {
        propsLines = null;
      propsState = null;
      fill(
        panel,
        group(
          t("scripts.script"),
          h("p.note", {}, scripts().length ? t("scripts.noOpen") : t("scripts.empty")),
        ),
      );
      return;
    }
    const linesEl = h("b", {}, String(doc.editor.text().split("\n").length));
    const stateEl = h("b", {}, doc.dirty ? t("scripts.notSaved") : t("scripts.saved"));
    propsLines = linesEl;
    propsState = stateEl;
    const findInput = h("input", {
      "data-key": "find",
      type: "text",
      spellcheck: "false",
      value: search.find,
      placeholder: t("scripts.findPlaceholder"),
      oninput: () => {
        search.find = findInput.value;
        search.note = "";
      },
      onkeydown: (event: KeyboardEvent) => {
        if (event.key === "Enter") {
          event.preventDefault();
          doFind("next");
        }
      },
    });
    const replaceInput = h("input", {
      "data-key": "replace",
      type: "text",
      spellcheck: "false",
      value: search.replace,
      placeholder: t("scripts.replacePlaceholder"),
      oninput: () => {
        search.replace = replaceInput.value;
      },
      onkeydown: (event: KeyboardEvent) => {
        if (event.key === "Enter") {
          event.preventDefault();
          doFind("replace");
        }
      },
    });
    fill(
      panel,
      group(
        t("scripts.script"),
        fact(t("scripts.name"), scriptName(doc.file)),
        h("div.field.fact", {}, h("span", {}, t("scripts.lines")), linesEl),
        h("div.field.fact", {}, h("span", {}, t("scripts.state")), stateEl),
        buttons(
          button(t("scripts.save"), () => void saveDoc(doc), { icon: "download", title: "Ctrl+S" }),
          button(t("scripts.renameTitle"), () => void openRenameDialog(doc), { icon: "pencil" }),
          button(t("scripts.remove"), () => void removeDoc(doc), { icon: "trash-2" }),
        ),
      ),
      group(
        t("scripts.pointer"),
        buttons(
          button(t("scripts.goToDefinition"), () => void goToDefinition(doc), { icon: "crosshair", title: "F12" }),
          button(t("scripts.rename"), () => void openRenameSymbolDialog(doc), { icon: "pencil", title: "F2" }),
        ),
      ),
      group(
        t("scripts.searchTitle"),
        h("label.field", {}, h("span", {}, t("scripts.findLabel")), findInput),
        h("label.field", {}, h("span", {}, t("scripts.replaceLabel")), replaceInput),
        buttons(
          button(t("scripts.findNext"), () => doFind("next"), { icon: "search" }),
          button(t("scripts.replaceOne"), () => doFind("replace"), { icon: "pencil" }),
          button(t("scripts.replaceAll"), () => doFind("all")),
        ),
        h("p.note.search-note", { hidden: !search.note }, search.note),
      ),
    );
  }

  function updatePropsFacts(doc: Doc): void {
    if (activeFile !== doc.file) return;
    if (propsLines) propsLines.textContent = String(doc.editor.text().split("\n").length);
    if (propsState) propsState.textContent = doc.dirty ? t("scripts.notSaved") : t("scripts.saved");
  }

  function doFind(action: "next" | "replace" | "all"): void {
    const doc = activeDoc();
    if (!doc) return;
    if (!search.find) {
      search.note = t("scripts.noMatch");
      const note = panel.querySelector<HTMLElement>(".search-note");
      if (note) {
        note.textContent = search.note;
        note.hidden = false;
      }
      return;
    }
    let found = false;
    if (action === "next") found = doc.editor.findNext(search.find, search.replace);
    else if (action === "replace") found = doc.editor.replaceOne(search.find, search.replace);
    else found = doc.editor.replaceEvery(search.find, search.replace);
    search.note = found
      ? action === "all"
        ? t("scripts.replaced")
        : ""
      : action === "all"
        ? t("scripts.noMatch")
        : t("scripts.noMatch");
    const note = panel.querySelector<HTMLElement>(".search-note");
    if (note) {
      note.textContent = search.note;
      note.hidden = !search.note;
    }
    if (action !== "next") {
      markDirty(doc, doc.editor.text() !== doc.savedText);
      scheduleDiagnostics();
      if (page === "history") scheduleCompare();
    }
    doc.editor.focus();
  }

  // ---- Language: diagnostics, completion help and jumps ----
  function scheduleDiagnostics(delay = 320): void {
    window.clearTimeout(diagTimer);
    diagTimer = window.setTimeout(() => void runDiagnostics(), delay);
  }

  async function runDiagnostics(): Promise<void> {
    if (disposed) return;
    const doc = activeDoc();
    if (!doc) {
      problemsState.list = [];
      problemsState.note = "";
      renderProblems();
      return;
    }
    if (diagRunning) {
      diagAgain = true;
      return;
    }
    diagRunning = true;
    const token = ++diagToken;
    const file = doc.file;
    const text = doc.editor.text();
    const reply = await app.ask<Problem[]>("lang_errors", { file, text });
    diagRunning = false;
    if (disposed) return;
    if (token !== diagToken) {
      diagAgain = true;
    } else if (!reply.ok) {
      problemsState.list = [];
      problemsState.note = t("scripts.languageDown", { message: reply.problems[0]?.message ?? "" });
      for (const one of docs.values()) one.editor.setDiagnostics([]);
      liveWrong(new Set());
      renderProblems();
    } else {
      problemsState.note = "";
      problemsState.list = reply.value ?? [];
      applyDiagnostics();
    }
    if (diagAgain) {
      diagAgain = false;
      scheduleDiagnostics(20);
    }
  }

  function liveWrong(next: Set<string>): void {
    if (!live) return;
    const before = live.wrong;
    const same = before.size === next.size && [...next].every((file) => before.has(file));
    live.wrong = next;
    if (!same) app.refresh();
  }

  function applyDiagnostics(): void {
    for (const doc of docs.values()) doc.editor.setDiagnostics(problemsState.list);
    const wrong = new Set<string>();
    for (const problem of problemsState.list) {
      if (problem.file && problem.severity !== "warning") wrong.add(problem.file);
    }
    liveWrong(wrong);
    renderProblems();
    const doc = activeDoc();
    if (doc) updatePropsFacts(doc);
  }

  function renderProblems(): void {
    const all = problemsState.list;
    const errors = all.filter((problem) => problem.severity !== "warning").length;
    const warnings = all.length - errors;
    pageButtons.problems.replaceChildren(
      icon("circle-alert"),
      t("scripts.problems"),
      ...(errors || warnings ? [h("span.badge", {}, String(all.length))] : []),
    );
    fill(
      problemsList,
      ...all.slice(0, 300).map((problem) => {
        const file = problem.file ?? activeFile ?? "";
        const where = `${scriptName(file)}${problem.line ? `, ${t("scripts.atLine", { line: problem.line })}` : ""}`;
        return h(
          "li",
          {},
          h(
            `button.problem-row.${problem.severity === "warning" ? "warning" : "error"}`,
            {
              type: "button",
              onclick: () => void revealFile(file, problem.line ?? 1, problem.column ?? 1),
            },
            icon(problem.severity === "warning" ? "triangle-alert" : "circle-alert"),
            h("span.problem-message", {}, problem.message),
            h("em", {}, where),
          ),
        );
      }),
    );
    if (problemsState.note) {
      problemsNote.hidden = false;
      problemsNote.textContent = problemsState.note;
      problemsNote.className = "note problems-note wrong";
    } else if (all.length === 0) {
      problemsNote.hidden = false;
      problemsNote.textContent = scripts().length ? t("scripts.noProblems") : t("scripts.empty");
      problemsNote.className = "note problems-note";
    } else {
      problemsNote.hidden = true;
    }
  }

  async function revealFile(file: string, line: number, column: number): Promise<void> {
    if (file.startsWith("types/")) {
      await peekDeclaration(file, { line });
      return;
    }
    if (!entryOf(file)) return;
    await selectFile(file, true, line, column);
  }

  async function goToDefinition(doc: Doc): Promise<void> {
    const pos = doc.editor.position();
    const reply = await app.ask<Span[]>("lang_definition", {
      file: doc.file,
      text: doc.editor.text(),
      line: pos.line,
      column: pos.column,
    });
    if (!reply.ok || !reply.value || reply.value.length === 0) {
      app.say(t("scripts.noDefinition"));
      return;
    }
    const target = reply.value[0]!;
    if (target.file.startsWith("types/")) {
      await peekDeclaration(target.file, { offset: target.start });
      return;
    }
    if (!entryOf(target.file)) return;
    const text = await app.ask<string>("read_file", { file: target.file });
    if (!text.ok || typeof text.value !== "string") return;
    const source = text.value;
    const before = source.slice(0, byteToUnit(source, target.start));
    const pieces = before.split("\n");
    const line = pieces.length;
    const column = pieces[pieces.length - 1]!.length + 1;
    await selectFile(target.file, true, line, column);
  }

  async function peekDeclaration(file: string, where: { line?: number; offset?: number }): Promise<void> {
    const reply = await app.ask<{ file: string; line: number; start: number; text: string }>("lang_peek_declaration", {
      file,
      ...where,
    });
    if (!reply.ok || !reply.value) return;
    const dialog = h(
      "dialog.scripts-dialog.peek",
      {},
      h("h2", {}, t("scripts.builtIn")),
      h("pre.peek-text", {}, reply.value.text),
      buttons(button(t("close"), () => dialog.close(), { kind: "main" })),
    );
    document.body.append(dialog);
    dialog.showModal();
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
  }


  // ---- Breakpoints and the debugger ----
  function applyPoints(points: PointView[]): void {
    const grouped = new Map<string, number[]>();
    for (const point of points) {
      const lines = grouped.get(point.file) ?? [];
      if (!lines.includes(point.line)) lines.push(point.line);
      grouped.set(point.file, lines);
    }
    pointsByFile = grouped;
    for (const doc of docs.values()) doc.editor.setBreakpoints(pointsByFile.get(doc.file) ?? []);
  }

  async function toggleBreakpoint(file: string, line: number): Promise<void> {
    const on = !(pointsByFile.get(file) ?? []).includes(line);
    const reply = await app.ask<{ breakpoints: PointView[] }>("debug_break", { file, line, on });
    if (!reply.ok) {
      debug.note = problemText(reply.problems[0]);
      renderDebug();
      return;
    }
    applyPoints(reply.value?.breakpoints ?? []);
  }

  function applyExecLineToDocs(): void {
    const state = debug.state;
    const at = state?.location;
    const markable = state && (state.status === "paused" || state.status === "step_limit" || state.status === "time_limit");
    for (const doc of docs.values()) {
      doc.editor.setExecLine(markable && at && at.file === doc.file ? at.line : null);
    }
  }

  async function applyDebugState(state: StateSnapshot | null): Promise<void> {
    debug.state = state;
    debug.deep.clear();
    debug.expanded.clear();
    debug.frame = state && state.call_stack.length ? state.call_stack.length - 1 : -1;
    if (state?.error) debug.error = state.error.message;
    else if (state && state.status !== "error") debug.error = "";
    applyExecLineToDocs();
    renderDebug();
    if (state) {
      const location = state.location;
      const markable = state.status === "paused" || state.status === "step_limit" || state.status === "time_limit";
      if (markable && location?.file && entryOf(location.file)) {
        const doc = await openFile(location.file, false);
        if (doc) {
          if (activeFile !== location.file) {
            activate(location.file, false);
            for (const one of docs.values()) one.wrapper.hidden = one.file !== activeFile;
          }
          applyExecLineToDocs();
          doc.editor.reveal(location.line);
        }
      }
    }
  }

  function statusText(state: StateSnapshot | null): string {
    if (!state) return t("scripts.noDebug");
    switch (state.status) {
      case "ready":
        return t("scripts.ready");
      case "running":
        return t("scripts.running");
      case "paused":
        return state.location ? t("scripts.pausedAt", { line: state.location.line }) : t("scripts.paused");
      case "done":
        return t("scripts.finished");
      case "step_limit":
        return t("scripts.stepLimit");
      case "time_limit":
        return t("scripts.timeLimit");
      case "error":
        return state.error?.message ?? t("scripts.failed");
    }
  }

  function renderDebug(): void {
    const state = debug.state;
    const busy = debug.busy !== null;
    const stopped = state && (state.status === "paused" || state.status === "step_limit" || state.status === "time_limit");
    runButton.disabled = busy || !activeDoc();
    pauseButton.disabled = !busy;
    overButton.disabled = busy || !stopped || !activeDoc();
    intoButton.disabled = busy || !stopped || !activeDoc();
    outButton.disabled = busy || !stopped || !activeDoc();
    stopButton.disabled = !busy && !state;
    debugStatus.textContent = debug.error || statusText(state);
    debugStatus.className = debug.error || state?.status === "error" ? "debug-status wrong" : "debug-status";
    debugNote.textContent = debug.note;
    renderStack();
    renderValues();
    renderOutput();
    renderEvents();
  }

  function renderStack(): void {
    const state = debug.state;
    const frames: StackFrame[] = state?.call_stack ?? [];
    if (!frames.length) {
      stackBox.replaceChildren(h("p.dim-note", {}, state ? t("scripts.noStack") : t("scripts.noDebug")));
      return;
    }
    fill(
      stackBox,
      ...[...frames].reverse().map((frame, reversed) => {
        const index = frames.length - 1 - reversed;
        return h(
          `button.stack-row${index === debug.frame ? ".selected" : ""}`,
          {
            type: "button",
            onclick: () => {
              debug.frame = index;
              debug.deep.clear();
              renderDebug();
              if (entryOf(frame.file)) void selectFile(frame.file, false, frame.line, 1);
            },
          },
          h("span.stack-fn", {}, frame.function === "<anonymous>" ? t("scripts.handler") : frame.function === "<module>" ? t("scripts.script") : frame.function),
          h("em", {}, t("scripts.atLine", { line: frame.line })),
        );
      }),
    );
  }

  function deepChildren(node: ObjectValue): { fields: NamedValue[]; items: Snapshot[]; entries: { key: Snapshot; value: Snapshot }[]; truncated: boolean } {
    return debug.deep.get(node.id) ?? node;
  }

  function valueElements(name: string, snapshot: Snapshot, depth: number): HTMLElement[] {
    if (snapshot.type !== "object") {
      return [
        h("div.val-row", { style: `--depth:${depth}` }, h("span.val-key", {}, name), h("span.val-preview", {}, snapshotPreview(snapshot))),
      ];
    }
    const node = snapshot;
    const children = deepChildren(node);
    const hasChildren = children.fields.length + children.items.length + children.entries.length > 0;
    const open = debug.expanded.has(node.id);
    const toggle = () => {
      if (open) {
        debug.expanded.delete(node.id);
      } else {
        debug.expanded.add(node.id);
        if (!debug.deep.has(node.id)) void loadDeep(node.id);
      }
      renderValues();
    };
    const rows: HTMLElement[] = [
      h(
        "button.val-row.branch",
        {
          type: "button",
          "aria-expanded": String(open),
          disabled: !hasChildren && !node.truncated,
          style: `--depth:${depth}`,
          onclick: toggle,
        },
        icon(open ? "chevron-down" : "chevron-right"),
        h("span.val-key", {}, name),
        h("span.val-preview", {}, snapshotPreview(node)),
      ),
    ];
    if (open) {
      for (const field of children.fields) rows.push(...valueElements(field.name, field.value, depth + 1));
      children.items.forEach((item, index) => rows.push(...valueElements(String(index), item, depth + 1)));
      for (const entry of children.entries) {
        const keyPreview = snapshotPreview(entry.key);
        rows.push(...valueElements(keyPreview, entry.value, depth + 1));
      }
      if (children.truncated) rows.push(h("div.val-row", { style: `--depth:${depth + 1}` }, h("span.val-key", {}, "…")));
    }
    return rows;
  }

  async function loadDeep(id: number): Promise<void> {
    if (debug.fetching.has(id)) return;
    debug.fetching.add(id);
    const reply = await app.ask<ValuesSnapshot>("debug_values", { object: id, depth: 8 });
    debug.fetching.delete(id);
    if (disposed || !reply.ok || !reply.value) return;
    debug.deep.set(id, {
      fields: reply.value.values,
      items: reply.value.items,
      entries: reply.value.entries,
      truncated: reply.value.truncated,
    });
    renderValues();
  }

  function namedElements(values: NamedValue[], depth: number): HTMLElement[] {
    return values.flatMap((value) => valueElements(value.name, value.value, depth));
  }

  function renderValues(): void {
    const state = debug.state;
    if (!state) {
      valuesBox.replaceChildren(h("p.dim-note", {}, t("scripts.noValues")));
      return;
    }
    const frame = state.call_stack[debug.frame];
    const rows: HTMLElement[] = [];
    if (frame) {
      rows.push(...namedElements(frame.locals, 0));
      if (frame.truncated) rows.push(h("p.dim-note", {}, t("scripts.more")));
      rows.push(h("h3.panel-head.sub", {}, h("span", {}, t("scripts.module"))));
      rows.push(...namedElements(state.module_variables, 0));
    } else {
      rows.push(...namedElements(state.module_variables, 0));
      if (!state.module_variables.length) rows.push(h("p.dim-note", {}, t("scripts.noValues")));
    }
    valuesBox.replaceChildren(...rows);
  }

  function renderOutput(): void {
    const state = debug.state;
    if (!state) {
      outputBox.textContent = t("scripts.noOutput");
      outputBox.classList.add("empty");
      return;
    }
    const lines = [...state.logs];
    for (const call of state.ui_calls) {
      const name = call.name.replace(/^.*::/, "");
      lines.push(`${name}(${call.args.map((arg) => JSON.stringify(arg)).join(", ")})`);
    }
    outputBox.classList.toggle("empty", lines.length === 0);
    outputBox.textContent = lines.length ? lines.join("\n") + (state.output_truncated ? "\n…" : "") : t("scripts.noOutput");
    outputBox.scrollTop = outputBox.scrollHeight;
  }

  function defaultsFor(info: EventInfo): Record<string, string | boolean> {
    const values = debug.values[info.name] ?? (debug.values[info.name] = {});
    for (const field of info.fields) {
      if (!(field.name in values)) {
        values[field.name] = field.kind === "bool" ? false : field.kind === "choice" ? field.choices[0] ?? "" : field.kind === "number" ? "0" : "";
      }
    }
    return values;
  }

  function currentEvent(): EventInfo | undefined {
    return debug.events.find((info) => info.name === debug.event) ?? debug.events[0];
  }

  function eventFieldRow(info: EventInfo, field: EventField): HTMLElement {
    const values = defaultsFor(info);
    const current = values[field.name];
    let control: HTMLElement;
    if (field.kind === "bool") {
      control = h("input", {
        "data-key": `ev-${info.name}-${field.name}`,
        type: "checkbox",
        checked: current === true,
        onchange: () => (values[field.name] = (control as HTMLInputElement).checked),
      });
    } else if (field.kind === "choice") {
      control = h(
        "select",
        {
          "data-key": `ev-${info.name}-${field.name}`,
          onchange: () => (values[field.name] = (control as HTMLSelectElement).value),
        },
        ...field.choices.map((choice) => h("option", { value: choice }, choice)),
      );
      (control as HTMLSelectElement).value = String(current ?? field.choices[0] ?? "");
    } else {
      control = h("input", {
        "data-key": `ev-${info.name}-${field.name}`,
        type: field.kind === "number" ? "number" : "text",
        step: field.kind === "number" ? "any" : undefined,
        spellcheck: "false",
        value: String(current ?? ""),
        oninput: () => (values[field.name] = (control as HTMLInputElement).value),
      });
    }
    const input = control as HTMLInputElement;
    input.setAttribute("aria-label", field.name);
    return h("label.event-field", { title: field.doc }, h("span", {}, field.name), control);
  }

  function selectEvent(name: string): void {
    debug.event = name;
    renderEvents();
  }

  function renderEvents(): void {
    if (!debug.events.length) {
      eventListBox.replaceChildren(h("p.dim-note", {}, t("scripts.loadingEvents")));
      eventForm.replaceChildren();
      return;
    }
    if (!debug.event || !debug.events.some((info) => info.name === debug.event)) debug.event = debug.events[0]!.name;
    fill(
      eventListBox,
      ...debug.events.map((info) =>
        h(
          `button.event-item${info.name === debug.event ? ".selected" : ""}`,
          {
            type: "button",
            role: "option",
            "aria-selected": String(info.name === debug.event),
            title: info.about,
            onclick: () => selectEvent(info.name),
          },
          info.name,
        ),
      ),
    );
    const info = currentEvent();
    if (!info) return;
    const fire = h("button.small.main-fire", { type: "submit", "data-key": "fire", disabled: debug.busy !== null }, icon("play"), t("scripts.fire"));
    fill(
      eventForm,
      ...info.fields.map((field) => eventFieldRow(info, field)),
      h("div.event-fire", {}, fire),
    );
  }

  async function ensureSaved(): Promise<boolean> {
    const doc = activeDoc();
    if (!doc) {
      debug.note = t("scripts.noScript");
      renderDebug();
      return false;
    }
    if (!(await saveAll(doc))) return false;
    return true;
  }

  function handleDebugProblems(problems: Problem[] | undefined): void {
    if (!problems || problems.length === 0) {
      debug.error = t("scripts.failed");
      return;
    }
    problemsState.list = problems;
    problemsState.note = "";
    applyDiagnostics();
    debug.note = problemText(problems[0]);
    setPage("problems");
  }

  async function runDebug(): Promise<void> {
    if (debug.busy) return;
    const doc = activeDoc();
    if (!(await ensureSaved()) || !doc) return;
    const token = debug.token;
    debug.busy = "run";
    debug.note = t("scripts.running");
    debug.error = "";
    renderDebug();
    const reply = await app.ask<{ state: StateSnapshot; breakpoints: PointView[] }>("debug_run", { file: doc.file });
    if (debug.token !== token) return;
    debug.busy = null;
    if (!reply.ok) {
      handleDebugProblems(reply.problems);
      renderDebug();
      return;
    }
    debug.note = "";
    if (reply.value) applyPoints(reply.value.breakpoints ?? []);
    await applyDebugState(reply.value?.state ?? null);
  }

  async function pauseDebug(): Promise<void> {
    if (!debug.busy) return;
    await app.ask("debug_pause");
  }

  async function stepDebug(mode: "over" | "into" | "out"): Promise<void> {
    if (debug.busy) return;
    const doc = activeDoc();
    if (!doc) return;
    const token = debug.token;
    debug.busy = "step";
    debug.note = "";
    renderDebug();
    const reply = await app.ask<{ state: StateSnapshot }>("debug_step", { mode, file: doc.file });
    if (debug.token !== token) return;
    debug.busy = null;
    if (!reply.ok) {
      handleDebugProblems(reply.problems);
      renderDebug();
      return;
    }
    debug.error = "";
    await applyDebugState(reply.value?.state ?? null);
  }

  async function stopDebug(): Promise<void> {
    debug.token++;
    debug.busy = null;
    debug.note = "";
    debug.error = "";
    await app.ask("debug_stop");
    applyExecLineToDocs();
    await applyDebugState(null);
  }

  function parseFields(info: EventInfo, values: Record<string, string | boolean>): { payload?: Record<string, unknown>; error?: string } {
    const payload: Record<string, unknown> = {};
    for (const field of info.fields) {
      const raw = values[field.name] ?? "";
      if (field.kind === "bool") payload[field.name] = raw === true;
      else if (field.kind === "number") {
        const text = String(raw).trim();
        const number = Number(text);
        if (text === "" || !Number.isFinite(number)) {
          return { error: t("scripts.badNumber", { field: field.name }) };
        }
        payload[field.name] = /int|long|uint|ulong/.test(field.type_text) ? Math.trunc(number) : number;
      } else if (field.kind === "choice") payload[field.name] = String(raw);
      else payload[field.name] = String(raw);
    }
    return { payload };
  }

  async function fireEvent(): Promise<void> {
    if (debug.busy) return;
    const info = currentEvent();
    if (!info) return;
    if (!(await ensureSaved())) return;
    const doc = activeDoc();
    if (!doc) return;
    const parsed = parseFields(info, defaultsFor(info));
    if (parsed.error) {
      debug.note = parsed.error;
      renderDebug();
      return;
    }
    const token = debug.token;
    debug.busy = "fire";
    debug.note = t("scripts.sending", { event: info.name });
    debug.error = "";
    renderDebug();
    const reply = await app.ask<FireOutcome>("debug_fire", {
      event: info.name,
      fields: parsed.payload ?? {},
      file: doc.file,
    });
    if (debug.token !== token) return;
    debug.busy = null;
    if (!reply.ok) {
      handleDebugProblems(reply.problems);
      renderDebug();
      return;
    }
    const outcome = reply.value;
    if (!outcome) return;
    if (outcome.error) {
      debug.error = outcome.error.message;
      debug.note = "";
    } else if (outcome.handlers === 0) {
      debug.note = t("scripts.noHandler", { event: info.name });
    } else {
      debug.note = t("scripts.fired", { event: info.name, handlers: outcome.handlers });
    }
    await applyDebugState(outcome.state);
  }

  // ---- History ----
  async function loadEvents(): Promise<void> {
    const reply = await app.ask<{ events: EventInfo[] }>("event_list");
    if (disposed) return;
    if (reply.ok && reply.value) {
      debug.events = reply.value.events;
      if (!debug.event && debug.events.length) debug.event = debug.events[0]!.name;
    } else {
      debug.note = problemText(reply.problems[0]);
    }
    renderEvents();
  }

  function renderVersionList(): void {
    pageButtons.history.replaceChildren(icon("history"), t("scripts.history"));
    if (!history.versions.length) {
      versionList.replaceChildren(h("p.dim-note", {}, t("scripts.noVersions")));
      return;
    }
    fill(
      versionList,
      ...history.versions.map((version) => {
        const subject = version.subject === "Initial GT Beyond Studio project" ? t("scripts.firstVersion") : version.subject;
        return h(
          "li",
          {},
          h(
            `button.version-row${version.id === history.selected ? ".selected" : ""}`,
            {
              type: "button",
              onclick: () => {
                history.selected = version.id;
                renderVersionList();
                scheduleCompare(0);
              },
            },
            h("span.version-message", {}, subject || "…"),
            h("em", {}, dateText(version.date)),
          ),
        );
      }),
    );
  }

  function renderHistoryNote(): void {
    historyNote.textContent = history.note;
    historyNote.hidden = !history.note;
    historyNote.className = history.note.startsWith(t("scripts.savedVersion")) ? "note history-note good" : "note history-note wrong";
  }

  async function refreshVersions(): Promise<void> {
    const token = ++versionsToken;
    const reply = await app.ask<{ versions: Version[] }>("version_list");
    if (disposed || token !== versionsToken) return;
    if (!reply.ok) {
      history.versions = [];
      history.selected = null;
      history.note = problemText(reply.problems[0]);
      history.loaded = true;
      renderHistoryNote();
      renderVersionList();
      await refreshCompare();
      await refreshBlame();
      return;
    }
    history.versions = reply.value?.versions ?? [];
    history.loaded = true;
    if (!history.selected || !history.versions.some((version) => version.id === history.selected)) {
      history.selected = history.versions[0]?.id ?? null;
    }
    renderVersionList();
    await refreshCompare();
    await refreshBlame();
  }

  async function saveVersion(): Promise<void> {
    const message = history.message.trim();
    if (!message) {
      history.note = t("scripts.needMessage");
      renderHistoryNote();
      versionMessageInput.focus();
      return;
    }
    const reply = await app.ask<{ commit: string; versions: Version[] }>("version_save", { message });
    if (disposed) return;
    if (!reply.ok) {
      history.note = problemText(reply.problems[0]);
      renderHistoryNote();
      return;
    }
    history.note = "";
    history.message = "";
    versionMessageInput.value = "";
    history.versions = reply.value?.versions ?? history.versions;
    history.selected = reply.value?.commit ?? history.selected;
    renderHistoryNote();
    renderVersionList();
    app.say(t("scripts.savedVersion"));
    window.setTimeout(() => {
      if (!disposed) app.say("");
    }, 2400);
    await refreshCompare();
    await refreshBlame();
  }

  function scheduleCompare(delay = 280): void {
    window.clearTimeout(compareTimer);
    compareTimer = window.setTimeout(() => void refreshCompare(), delay);
  }

  function unifiedRow(
    oldLine: number | null,
    newLine: number | null,
    sign: string,
    text: string,
    kind: "same" | "removed" | "added",
  ): HTMLElement {
    return h(
      `div.cmp-row.${kind}`,
      {},
      h("span.cmp-oldnum", {}, oldLine === null ? "" : String(oldLine)),
      h("span.cmp-newnum", {}, newLine === null ? "" : String(newLine)),
      h("span.cmp-sign", {}, sign),
      h("span.cmp-text", {}, text),
    );
  }

  async function refreshCompare(): Promise<void> {
    const doc = activeDoc();
    const commit = history.selected;
    const token = ++compareToken;
    if (!doc || !commit) {
      thenTitle.textContent = "";
      nowTitle.textContent = "";
      bringBackButton.disabled = true;
      compareGrid.replaceChildren(h("p.dim-note", {}, commit ? t("scripts.noOpen") : t("scripts.chooseVersion")));
      return;
    }
    const file = doc.file;
    const reply = await app.ask<{ text: string | null; missing: boolean }>("version_file", { commit, file });
    if (disposed || token !== compareToken) return;
    if (!reply.ok) {
      thenTitle.textContent = t("scripts.then");
      nowTitle.textContent = t("scripts.now");
      bringBackButton.disabled = true;
      compareGrid.replaceChildren(h("p.dim-note.wrong", {}, problemText(reply.problems[0])));
      return;
    }
    const oldText = reply.value?.missing ? "" : reply.value?.text ?? "";
    const currentDoc = docs.get(file);
    const nowText = currentDoc?.editor.text() ?? (await app.ask<string>("read_file", { file })).value ?? "";
    if (disposed || token !== compareToken) return;
    const { rows, changed } = lineDiff(oldText, nowText);
    const version = history.versions.find((one) => one.id === commit);
    const subject = version?.subject === "Initial GT Beyond Studio project" ? t("scripts.firstVersion") : version?.subject ?? "";
    thenTitle.textContent = `${t("scripts.then")}${subject ? ` · ${subject}` : ""}`;
    nowTitle.textContent = `${t("scripts.now")} · ${scriptName(file)}`;
    bringBackButton.disabled = false;
    const nodes: HTMLElement[] = [];
    if (reply.value?.missing) nodes.push(h("p.dim-note", {}, t("scripts.notInVersion")));
    else if (!changed) nodes.push(h("p.dim-note", {}, t("scripts.noChanges")));
    for (const row of rows) {
      if (row.left && row.right && row.left.kind === "same" && row.right.kind === "same") {
        nodes.push(unifiedRow(row.left.line, row.right.line, " ", row.left.text, "same"));
      } else {
        if (row.left) nodes.push(unifiedRow(row.left.line, null, "−", row.left.text, "removed"));
        if (row.right) nodes.push(unifiedRow(null, row.right.line, "+", row.right.text, "added"));
      }
    }
    compareGrid.replaceChildren(...nodes);
  }

  async function refreshBlame(): Promise<void> {
    const doc = activeDoc();
    const token = ++blameToken;
    if (!doc) {
      blameBox.replaceChildren(h("p.dim-note", {}, t("scripts.noBlame")));
      return;
    }
    const reply = await app.ask<BlameLine[]>("version_blame", { file: doc.file });
    if (disposed || token !== blameToken) return;
    if (!reply.ok) {
      blameBox.replaceChildren(h("p.dim-note.wrong", {}, problemText(reply.problems[0])));
      return;
    }
    const lines = reply.value ?? [];
    if (!lines.length) {
      blameBox.replaceChildren(h("p.dim-note", {}, t("scripts.noBlame")));
      return;
    }
    fill(
      blameBox,
      ...lines.map((line) => {
        const subject = line.subject === "Initial GT Beyond Studio project" ? t("scripts.firstVersion") : line.subject;
        return h(
          "div.blame-row",
          { title: `${line.author} · ${subject}` },
          h("span.blame-num", {}, String(line.line)),
          h("span.blame-text", {}, line.text),
          h("em", {}, `${line.author} · ${dateText(line.date)}`),
        );
      }),
    );
  }

  async function bringBack(): Promise<void> {
    const commit = history.selected;
    const doc = activeDoc();
    if (!commit || !doc) return;
    if (!(await saveAll(doc))) return;
    doc.moving = true;
    const done = await app.run("version_restore", { commit, file: doc.file });
    if (!done) {
      doc.moving = false;
      return;
    }
    await reloadDocNow(doc);
    doc.moving = false;
    app.say(t("scripts.broughtBack"));
    window.setTimeout(() => {
      if (!disposed) app.say("");
    }, 2400);
    scheduleDiagnostics(10);
    if (page === "history") {
      scheduleCompare(0);
      await refreshBlame();
    }
  }

  async function refreshHistory(): Promise<void> {
    await refreshVersions();
  }

  // ---- Pages ----
  function setPage(next: "problems" | "debugger" | "history"): void {
    page = next;
    for (const name of ["problems", "debugger", "history"] as const) {
      pageButtons[name].setAttribute("aria-selected", String(name === page));
      pageButtons[name].classList.toggle("active", name === page);
    }
    problemsPage.hidden = page !== "problems";
    debugPage.hidden = page !== "debugger";
    historyPage.hidden = page !== "history";
    if (page === "debugger") {
      renderDebug();
      void refreshDebug();
    }
    if (page === "history") void refreshHistory();
  }

  async function refreshDebug(): Promise<void> {
    const reply = await app.ask<{ state: StateSnapshot | null }>("debug_state");
    if (disposed || !reply.ok) return;
    if (reply.value?.state) await applyDebugState(reply.value.state);
    else renderDebug();
  }

  // ---- Tools, updates and the start ----
  let toolState: Tool[] = [];
  function makeTools(): Tool[] {
    const doc = activeDoc();
    return [
      { id: "new-script", icon: "plus", label: t("scripts.newScript"), run: () => void openNewDialog() },
      { id: "save", icon: "download", label: t("scripts.save"), disabled: !doc, apart: true, run: () => doc && void saveDoc(doc) },
      { id: "find", icon: "search", label: t("scripts.find"), disabled: !doc, run: () => doc?.editor.openSearch() },
    ];
  }

  function update(): void {
    if (disposed) return;
    if (currentLanguage !== language()) {
      currentLanguage = language();
      for (const doc of docs.values()) doc.editor.reconfigureLanguage();
      pageButtons.problems.replaceChildren(icon("circle-alert"), t("scripts.problems"));
      pageButtons.debugger.replaceChildren(icon("play"), t("scripts.debugger"));
      pageButtons.history.replaceChildren(icon("history"), t("scripts.history"));
      for (const node of root.querySelectorAll<HTMLElement>("[data-i18n]")) {
        node.textContent = t(node.dataset.i18n ?? "");
      }
      for (const [element, key] of textButtons) {
        const last = element.lastChild;
        if (last && last.nodeType === Node.TEXT_NODE) last.nodeValue = t(key);
      }
      versionMessageInput.placeholder = t("scripts.versionPlaceholder");
      updateTabClasses();
      renderVersionList();
      renderHistoryNote();
      renderProblems();
      renderDebug();
      app.refresh();
    }
    syncProject();
    renderEmpty();
    if (emptyBox.hidden) {
      const selected = app.selected("scripts");
      const wanted = selected && selected !== "" ? selected : activeFile;
      if (wanted && docs.has(wanted)) {
        if (activeFile !== wanted) activate(wanted, false);
      } else if (wanted && entryOf(wanted)) {
        void openFile(wanted, false).then((doc) => {
          if (doc && !disposed) {
            activate(wanted, false);
            if (selected === wanted) app.select("scripts", wanted);
          }
        });
      } else if (!activeFile) {
        const first = scripts()[0];
        if (first) void openFile(first, false).then((doc) => doc && !disposed && activate(first, false));
      }
      if (activeFile) {
        for (const doc of docs.values()) doc.wrapper.hidden = doc.file !== activeFile;
      }
    }
    renderProperties();
    renderNotice();
    renderProblems();
    if (page === "debugger") renderDebug();
    toolState = makeTools();
    if (!initialised) {
      initialised = true;
      void loadEvents();
      void refreshVersions();
      scheduleDiagnostics(20);
    }
  }

  // Keyboard shortcuts beyond the editor (Ctrl+S anywhere in this view).
  const onKey = (event: KeyboardEvent) => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
    if (event.key.toLowerCase() === "s") {
      event.preventDefault();
      const doc = activeDoc();
      if (doc) void saveDoc(doc);
    }
  };
  root.addEventListener("keydown", onKey);

  setPage("problems");

  return {
    update,
    tools: () => {
      toolState = makeTools();
      return toolState;
    },
    unsaved: () => [...docs.values()].filter((doc) => doc.dirty).map((doc) => scriptName(doc.file)),
    async save() {
      for (const doc of [...docs.values()]) if (!(await saveAll(doc))) return false;
      return true;
    },
    close() {
      disposed = true;
      window.clearTimeout(diagTimer);
      window.clearTimeout(compareTimer);
      root.removeEventListener("keydown", onKey);
      for (const doc of docs.values()) doc.editor.destroy();
      docs.clear();
      void app.ask("debug_stop");
      if (live?.active() === activeFile) live = null;
    },
  };
}

export const scripts: Area = { id: "scripts", icon: "file-code", tree, open };
