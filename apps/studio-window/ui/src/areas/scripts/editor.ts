// The script editor: CodeMirror 6 in the Studio's colours, with the language service behind it.

import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
  pickedCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { javascript } from "@codemirror/lang-javascript";
import { bracketMatching, HighlightStyle, indentOnInput, syntaxHighlighting } from "@codemirror/language";
import { setDiagnostics, type Diagnostic } from "@codemirror/lint";
import { findNext, openSearchPanel, replaceAll, replaceNext, search, searchKeymap, SearchQuery, setSearchQuery } from "@codemirror/search";
import {
  Compartment,
  EditorState,
  RangeSet,
  RangeSetBuilder,
  StateEffect,
  StateField,
  Transaction,
} from "@codemirror/state";
import {
  Decoration,
  drawSelection,
  dropCursor,
  EditorView,
  GutterMarker,
  gutterLineClass,
  lineNumberMarkers,
  highlightActiveLine,
  highlightActiveLineGutter,
  hoverTooltip,
  keymap,
  lineNumbers,
  type DecorationSet,
  type Tooltip,
  type ViewUpdate,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import type { App } from "../../app.js";
import type { Problem } from "../../bridge.js";
import { h } from "../../dom.js";
import { t } from "../../i18n.js";
import {
  byteToUnit,
  kindLabel,
  type Completions,
  type Hover,
  type SignatureHelp,
} from "./model.js";

export interface EditorHooks {
  /** The text changed (typing, undo, a replacement from outside). */
  changed(): void;
  save(): void;
  rename(): void;
  definition(): void;
  toggleBreak(line: number): void;
}

const setBreaks = StateEffect.define<number[]>();
const setBreakLines = StateEffect.define<number[]>();
const setExecLine = StateEffect.define<number | null>();

class BreakMarker extends GutterMarker {
  elementClass = "cm-breakmark";
  toDOM(): Node {
    return h("span.bp-dot");
  }
}

const breakMarker = new BreakMarker();

const breakField = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(markers, tr) {
    let next = markers.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setBreaks)) {
        const builder = new RangeSetBuilder<GutterMarker>();
        const lines = [...new Set(effect.value)]
          .filter((line) => line >= 1 && line <= tr.state.doc.lines)
          .sort((a, b) => a - b);
        for (const number of lines) {
          const line = tr.state.doc.line(number);
          builder.add(line.from, line.from, breakMarker);
        }
        next = builder.finish();
      }
    }
    return next;
  },
  provide: (field) => lineNumberMarkers.compute([field], (state) => state.field(field)),
});

const breakLines = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    let next = deco.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setBreakLines)) {
        const ranges = [...new Set(effect.value)]
          .filter((line) => line >= 1 && line <= tr.state.doc.lines)
          .sort((a, b) => a - b)
          .map((line) => Decoration.line({ class: "cm-break-line" }).range(tr.state.doc.line(line).from));
        next = Decoration.set(ranges, true);
      }
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

class ExecGutterMarker extends GutterMarker {
  elementClass = "cm-exec-number";
}
const execGutterMarker = new ExecGutterMarker();

const execGutter = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(markers, tr) {
    let next = markers.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setExecLine)) {
        const line = effect.value;
        next =
          line === null || line < 1 || line > tr.state.doc.lines
            ? RangeSet.empty
            : RangeSet.of([execGutterMarker.range(tr.state.doc.line(line).from)]);
      }
    }
    return next;
  },
  provide: (field) => gutterLineClass.compute([field], (state) => state.field(field)),
});

const execLine = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    let next = deco.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setExecLine)) {
        const line = effect.value;
        if (line === null || line < 1 || line > tr.state.doc.lines) next = Decoration.none;
        else next = Decoration.set([Decoration.line({ class: "cm-exec-line" }).range(tr.state.doc.line(line).from)]);
      }
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

const studioHighlight = HighlightStyle.define([
  { tag: tags.keyword, color: "var(--chosen)" },
  { tag: [tags.string, tags.regexp, tags.escape, tags.special(tags.string)], color: "var(--good)" },
  { tag: [tags.number, tags.bool, tags.null, tags.atom], color: "var(--value)" },
  { tag: [tags.comment, tags.meta], color: "var(--muted)", fontStyle: "italic" },
  { tag: [tags.typeName, tags.className, tags.namespace], color: "var(--value)" },
  { tag: tags.propertyName, color: "var(--value)" },
  { tag: [tags.function(tags.variableName), tags.labelName], color: "var(--warn)" },
  { tag: [tags.definition(tags.variableName), tags.variableName], color: "var(--ink)" },
  { tag: [tags.operator, tags.punctuation, tags.separator], color: "var(--text)" },
  { tag: tags.invalid, color: "var(--bad)" },
]);

const studioTheme = EditorView.theme(
  {
    "&": {
      height: "100%",
      color: "var(--ink)",
      backgroundColor: "var(--well)",
      fontSize: "13px",
    },
    ".cm-scroller": {
      fontFamily: '"Cascadia Mono", "Consolas", "DejaVu Sans Mono", monospace',
      lineHeight: "20px",
    },
    ".cm-content": { caretColor: "var(--value)", padding: "8px 0" },
    ".cm-gutters": {
      backgroundColor: "var(--panel)",
      color: "var(--muted)",
      border: "none",
      borderRight: "1px solid var(--edge)",
    },
    ".cm-lineNumbers .cm-gutterElement": {
      display: "flex",
      alignItems: "center",
      justifyContent: "flex-end",
      gap: "4px",
      padding: "0 8px 0 10px",
      minWidth: "36px",
      cursor: "pointer",
    },
    ".bp-dot": {
      flex: "none",
      display: "inline-block",
      width: "7px",
      height: "7px",
      borderRadius: "50%",
      background: "var(--chosen)",
    },
    ".exec-arrow": {
      display: "inline-block",
      width: "0",
      height: "0",
      marginLeft: "1px",
      borderTop: "5px solid transparent",
      borderBottom: "5px solid transparent",
      borderLeft: "7px solid var(--warn)",
    },
    ".cm-activeLine": { backgroundColor: "rgb(255 255 255 / 0.035)" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--ink)" },
    ".cm-break-line": { boxShadow: "inset 2px 0 0 var(--chosen)" },
    ".cm-exec-line": { backgroundColor: "rgb(232 182 76 / 0.22)", boxShadow: "inset 3px 0 0 var(--warn)" },
    ".cm-gutterElement.cm-exec-number": { color: "var(--warn)" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "#35556a",
    },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--value)" },
    ".cm-matchingBracket": { backgroundColor: "rgb(180 216 232 / 0.22)", outline: "1px solid var(--value)" },
    ".cm-tooltip": {
      backgroundColor: "var(--panel)",
      color: "var(--text)",
      border: "1px solid var(--edge)",
      borderRadius: "4px",
      boxShadow: "0 8px 24px rgb(0 0 0 / 0.5)",
    },
    ".cm-tooltip-hover": { padding: "0" },
    ".cm-tooltip-autocomplete ul": { fontFamily: '"Cascadia Mono", "Consolas", "DejaVu Sans Mono", monospace' },
    ".cm-tooltip-autocomplete ul li": { padding: "2px 8px", color: "var(--ink)" },
    ".cm-tooltip-autocomplete ul li[aria-selected]": { backgroundColor: "var(--chosen)", color: "#16110a" },
    ".cm-tooltip-autocomplete ul li .cm-completionDetail": { color: "var(--muted)", fontStyle: "normal" },
    ".cm-tooltip-autocomplete ul li[aria-selected] .cm-completionDetail": { color: "#3b2a12" },
    ".cm-completionIcon": { color: "var(--value)", opacity: "0.9" },
    ".cm-lintRange-error": { backgroundImage: "none", textDecoration: "underline wavy var(--bad)", textDecorationSkipInk: "none" },
    ".cm-lintRange-warning": { backgroundImage: "none", textDecoration: "underline wavy var(--warn)", textDecorationSkipInk: "none" },
    ".cm-diagnostic-error": { borderLeft: "3px solid var(--bad)" },
    ".cm-diagnostic-warning": { borderLeft: "3px solid var(--warn)" },
    ".cm-searchMatch": { backgroundColor: "rgb(240 138 29 / 0.3)", outline: "1px solid var(--chosen)" },
    ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "rgb(240 138 29 / 0.65)" },
    ".cm-selectionMatch": { backgroundColor: "rgb(180 216 232 / 0.15)" },
    ".cm-panels": { backgroundColor: "var(--panel)", color: "var(--text)", borderBottom: "1px solid var(--edge)" },
    ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--edge)" },
    ".cm-search": {
      display: "flex",
      flexWrap: "wrap",
      alignItems: "center",
      gap: "4px 8px",
      padding: "6px 8px",
      backgroundColor: "var(--panel)",
      color: "var(--text)",
    },
    ".cm-search input": {
      height: "24px",
      color: "var(--value)",
      backgroundColor: "var(--well)",
      border: "1px solid var(--edge)",
      borderRadius: "4px",
      padding: "0 6px",
    },
    ".cm-search button": {
      height: "24px",
      padding: "0 8px",
      color: "var(--ink)",
      backgroundColor: "var(--raised)",
      border: "1px solid var(--edge)",
      borderRadius: "4px",
    },
    ".cm-search button:hover": { backgroundColor: "#45494d" },
    ".cm-search label": { color: "var(--text)" },
    ".cm-panel input[type=checkbox]": { width: "16px", height: "16px" },
  },
  { dark: true },
);

function phrases(): Record<string, string> {
  return {
    Find: t("scripts.find"),
    Replace: t("scripts.replace"),
    next: t("scripts.next"),
    previous: t("scripts.previous"),
    all: t("scripts.all"),
    "match case": t("scripts.matchCase"),
    "by word": t("scripts.byWord"),
    regexp: t("scripts.regexp"),
    replace: t("scripts.replaceOne"),
    "replace all": t("scripts.replaceAll"),
    close: t("scripts.close"),
    "current match": t("scripts.currentMatch"),
    "Go to line": t("scripts.gotoLine"),
    go: t("scripts.go"),
    "on line": t("scripts.onLine"),
    "replaced $ matches": t("scripts.replacedMatches"),
    "replaced match on line $": t("scripts.replacedLine"),
  };
}

export interface EditorPosition {
  line: number;
  column: number;
  pos: number;
}

export class ScriptEditor {
  readonly view: EditorView;
  file: string;
  private readonly app: App;
  private readonly hooks: EditorHooks;
  private readonly phraseSlot = new Compartment();
  private readonly signatureBox: HTMLElement | null;
  private signatureTimer = 0;
  private signatureToken = 0;

  constructor(options: {
    app: App;
    file: string;
    text: string;
    host: HTMLElement;
    signature?: HTMLElement;
    hooks: EditorHooks;
  }) {
    this.app = options.app;
    this.file = options.file;
    this.hooks = options.hooks;
    this.signatureBox = options.signature ?? null;

    const updateListener = EditorView.updateListener.of((update: ViewUpdate) => {
      if (update.docChanged) this.hooks.changed();
      if (update.docChanged || update.selectionSet) this.scheduleSignature();
    });

    this.view = new EditorView({
      parent: options.host,
      state: EditorState.create({
        doc: options.text,
        extensions: [
          this.phraseSlot.of(EditorState.phrases.of(phrases())),
          breakField,
          breakLines,
          execGutter,
          execLine,
          lineNumbers({
            domEventHandlers: {
              mousedown: (view, line) => {
                this.hooks.toggleBreak(view.state.doc.lineAt(line.from).number);
                return true;
              },
            },
          }),
          highlightActiveLine(),
          highlightActiveLineGutter(),
          drawSelection(),
          dropCursor(),
          history(),
          indentOnInput(),
          bracketMatching(),
          closeBrackets(),
          javascript({ typescript: true }),
          syntaxHighlighting(studioHighlight, { fallback: true }),
          autocompletion({
            override: [this.completionSource.bind(this)],
            activateOnTyping: true,
            activateOnTypingDelay: 180,
            defaultKeymap: true,
            icons: true,
          }),
          hoverTooltip(this.hoverSource.bind(this), { hoverTime: 350 }),
          search({ top: true }),
          EditorState.tabSize.of(2),
          studioTheme,
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                this.hooks.save();
                return true;
              },
            },
            {
              key: "F2",
              preventDefault: true,
              run: () => {
                this.hooks.rename();
                return true;
              },
            },
            {
              key: "F12",
              preventDefault: true,
              run: () => {
                this.hooks.definition();
                return true;
              },
            },
            ...closeBracketsKeymap,
            ...completionKeymap,
            ...defaultKeymap,
            ...searchKeymap,
            ...historyKeymap,
            indentWithTab,
          ]),
          updateListener,
        ],
      }),
    });
    if (this.signatureBox) this.signatureBox.hidden = true;
  }

  text(): string {
    return this.view.state.doc.toString();
  }

  hasFocus(): boolean {
    return this.view.hasFocus;
  }

  position(): EditorPosition {
    const head = this.view.state.selection.main.head;
    const line = this.view.state.doc.lineAt(head);
    return { line: line.number, column: head - line.from + 1, pos: head };
  }

  positionAt(pos: number): EditorPosition {
    const line = this.view.state.doc.lineAt(pos);
    return { line: line.number, column: pos - line.from + 1, pos };
  }

  focus(line?: number): void {
    this.view.focus();
    if (line === undefined) return;
    this.goto(line);
  }

  goto(line: number, column = 1): void {
    const number = Math.min(Math.max(1, line), this.view.state.doc.lines);
    const target = this.view.state.doc.line(number);
    const pos = Math.min(target.from + Math.max(0, column - 1), target.to);
    this.view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
  }

  reveal(line: number): void {
    const number = Math.min(Math.max(1, line), this.view.state.doc.lines);
    const target = this.view.state.doc.line(number);
    this.view.dispatch({ effects: EditorView.scrollIntoView(target.from, { y: "center" }) });
  }

  setText(text: string, quiet = false): void {
    const current = this.text();
    if (current === text) return;
    const head = Math.min(this.view.state.selection.main.head, text.length);
    this.view.dispatch({
      changes: { from: 0, to: current.length, insert: text },
      selection: { anchor: head },
      annotations: quiet ? [Transaction.addToHistory.of(false)] : [],
    });
  }

  setFile(file: string): void {
    this.file = file;
  }

  reconfigureLanguage(): void {
    this.view.dispatch({ effects: this.phraseSlot.reconfigure(EditorState.phrases.of(phrases())) });
  }

  setDiagnostics(problems: Problem[]): void {
    const doc = this.view.state.doc;
    const diagnostics: Diagnostic[] = problems
      .filter((problem) => !problem.file || problem.file === this.file)
      .map((problem) => {
        let from = 0;
        let to = Math.min(doc.length, 1);
        if (problem.line !== undefined && doc.length > 0) {
          const number = Math.min(Math.max(1, problem.line), doc.lines);
          const line = doc.line(number);
          const column = Math.max(0, (problem.column ?? 1) - 1);
          from = Math.min(line.from + column, line.to);
          const rest = line.text.slice(from - line.from);
          const word = rest.match(/^[A-Za-z0-9_$]+/);
          if (word) to = Math.min(line.to, from + word[0].length);
          else if (from < line.to) to = from + 1;
          else to = from;
        }
        return {
          from: Math.min(from, doc.length),
          to: Math.min(Math.max(to, from), doc.length),
          severity: problem.severity === "warning" ? "warning" : "error",
          source: problem.code,
          message: problem.message,
        } satisfies Diagnostic;
      });
    this.view.dispatch(setDiagnostics(this.view.state, diagnostics));
  }

  setBreakpoints(lines: number[]): void {
    const sorted = [...new Set(lines)].sort((a, b) => a - b);
    this.view.dispatch({
      effects: [setBreaks.of(sorted), setBreakLines.of(sorted)],
    });
  }

  setExecLine(line: number | null): void {
    this.view.dispatch({ effects: setExecLine.of(line) });
  }

  openSearch(): void {
    this.view.focus();
    openSearchPanel(this.view);
  }

  private setQuery(find: string, replace: string): void {
    this.view.dispatch({
      effects: setSearchQuery.of(
        new SearchQuery({ search: find, replace, caseSensitive: false, literal: true }),
      ),
    });
  }

  findNext(find: string, replace: string): boolean {
    if (!find) return false;
    this.setQuery(find, replace);
    return findNext(this.view);
  }

  replaceOne(find: string, replace: string): boolean {
    if (!find) return false;
    this.setQuery(find, replace);
    const selected = this.view.state.selection.main;
    const query = new SearchQuery({ search: find, replace, caseSensitive: false, literal: true });
    if (!selected.empty) {
      const cursor = query.getCursor(this.view.state, selected.from, selected.to);
      const match = cursor.next();
      if (!match.done && match.value.from === selected.from && match.value.to === selected.to) {
        return replaceNext(this.view);
      }
    }
    if (!findNext(this.view)) return false;
    return replaceNext(this.view);
  }

  replaceEvery(find: string, replace: string): boolean {
    if (!find) return false;
    this.setQuery(find, replace);
    return replaceAll(this.view);
  }

  private scheduleSignature(): void {
    if (!this.signatureBox) return;
    window.clearTimeout(this.signatureTimer);
    this.signatureTimer = window.setTimeout(() => void this.showSignature(), 160);
  }

  private async showSignature(): Promise<void> {
    const box = this.signatureBox;
    if (!box) return;
    const token = ++this.signatureToken;
    const pos = this.position();
    if (pos.line < 1) return;
    const reply = await this.app.ask<SignatureHelp>("lang_signature", {
      file: this.file,
      text: this.text(),
      line: pos.line,
      column: pos.column,
    });
    if (token !== this.signatureToken || !this.signatureBox) return;
    if (!reply.ok || !reply.value || reply.value.items.length === 0) {
      box.hidden = true;
      return;
    }
    const help = reply.value;
    const index = Math.min(Math.max(0, help.active_signature ?? 0), help.items.length - 1);
    const active = help.items[index]!;
    const line = h("span.sig");
    if (active.prefix) line.append(active.prefix);
    active.parameters.forEach((parameter, at) => {
      if (at > 0) line.append(", ");
      line.append(at === help.active_parameter ? h("b", {}, parameter.name) : h("span", {}, parameter.name));
    });
    if (active.suffix) line.append(active.suffix);
    box.replaceChildren(line);
    if (active.documentation) box.append(h("em", {}, active.documentation));
    box.hidden = false;
  }

  private async completionSource(context: CompletionContext): Promise<CompletionResult | null> {
    const pos = context.pos;
    const text = context.state.doc.toString();
    const line = context.state.doc.lineAt(pos);
    const column = pos - line.from + 1;
    const reply = await this.app.ask<Completions>("lang_complete", {
      file: this.file,
      text,
      line: line.number,
      column,
    });
    if (context.aborted || !reply.ok || !reply.value || reply.value.items.length === 0) return null;
    const before = line.text.slice(0, pos - line.from);
    const word = before.match(/[A-Za-z0-9_$]*$/);
    const from = pos - (word ? word[0].length : 0);
    const options = reply.value.items.map((item) => {
      const insert = item.insert_text ?? item.label;
      const replacement = item.replacement;
      return {
        label: item.label,
        type: kindLabel(item.kind),
        detail: item.source,
        sortText: item.sort_text,
        apply: replacement
          ? (view: EditorView, completion: Completion, _from: number, _to: number) => {
              const start = byteToUnit(text, replacement.start);
              const end = byteToUnit(text, replacement.end);
              const at = Math.min(start, view.state.doc.length);
              const until = Math.min(Math.max(end, at), view.state.doc.length);
              const data = item.insert_text ?? item.label;
              view.dispatch({
                changes: { from: at, to: until, insert: data },
                selection: { anchor: at + data.length },
                userEvent: "input.complete",
                annotations: pickedCompletion.of(completion),
              });
            }
          : insert,
      };
    });
    return { from, options };
  }

  private async hoverSource(view: EditorView, pos: number): Promise<Tooltip | null> {
    const text = view.state.doc.toString();
    if (!text) return null;
    const at = Math.min(pos, text.length);
    const line = view.state.doc.lineAt(at);
    const column = at - line.from + 1;
    const reply = await this.app.ask<Hover | null>("lang_hover", {
      file: this.file,
      text,
      line: line.number,
      column,
    });
    if (!reply.ok || !reply.value) return null;
    const hover = reply.value;
    const from = Math.min(byteToUnit(text, hover.start), view.state.doc.length);
    const end = Math.min(byteToUnit(text, hover.end), view.state.doc.length);
    return {
      pos: from,
      end: Math.max(end, from),
      above: true,
      create: () => {
        const box = h("div.help", {});
        box.append(h("b.help-sig", {}, hover.text));
        if (hover.documentation) box.append(h("p.help-doc", {}, hover.documentation));
        return { dom: box };
      },
    };
  }

  destroy(): void {
    window.clearTimeout(this.signatureTimer);
    this.signatureToken++;
    this.view.destroy();
  }
}
