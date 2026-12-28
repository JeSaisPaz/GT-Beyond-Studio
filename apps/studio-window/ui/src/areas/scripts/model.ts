// What the scripts area asks of the Studio, and the small pure helpers around it.

import type { Problem } from "../../bridge.js";
import { language } from "../../i18n.js";

export type { Problem };

export interface Span {
  file: string;
  start: number;
  end: number;
}

export interface CompletionItem {
  label: string;
  kind: string;
  sort_text?: string;
  insert_text?: string;
  source?: string;
  replacement?: Span;
}

export interface Completions {
  is_incomplete: boolean;
  items: CompletionItem[];
}

export interface Hover {
  file: string;
  start: number;
  end: number;
  kind?: string;
  text: string;
  documentation: string;
}

export interface SignatureParameter {
  name: string;
  documentation: string;
}

export interface Signature {
  prefix: string;
  parameters: SignatureParameter[];
  suffix: string;
  documentation: string;
}

export interface SignatureHelp {
  active_signature?: number;
  active_parameter?: number;
  items: Signature[];
}

export interface EventField {
  name: string;
  kind: "string" | "number" | "bool" | "choice";
  type_text: string;
  doc: string;
  choices: string[];
}

export interface EventInfo {
  name: string;
  about: string;
  fields: EventField[];
}

export interface NamedValue {
  name: string;
  value: Snapshot;
}

export interface Scalar {
  type: "scalar";
  kind: string;
  value: unknown;
  truncated: boolean;
}

export interface ObjectValue {
  type: "object";
  id: number;
  kind: string;
  name: string | null;
  fields: NamedValue[];
  items: Snapshot[];
  entries: { key: Snapshot; value: Snapshot }[];
  truncated: boolean;
}

export interface CycleValue {
  type: "cycle";
  id: number;
}

export interface LimitValue {
  type: "limit";
  reason: string;
}

export type Snapshot = Scalar | ObjectValue | CycleValue | LimitValue;

export interface ValuesSnapshot {
  values: NamedValue[];
  items: Snapshot[];
  entries: { key: Snapshot; value: Snapshot }[];
  truncated: boolean;
}

export interface Location {
  function: string;
  file: string;
  line: number;
}

export interface DebugError {
  code: string;
  message: string;
}

export interface StackFrame {
  function: string;
  file: string;
  line: number;
  locals: NamedValue[];
  truncated: boolean;
}

export interface UiCall {
  name: string;
  args: string[];
}

export interface StateSnapshot {
  status: "ready" | "running" | "paused" | "done" | "step_limit" | "time_limit" | "error";
  reason: string;
  breakpoint: number | null;
  location: Location | null;
  call_stack: StackFrame[];
  module_variables: NamedValue[];
  module_variables_truncated: boolean;
  logs: string[];
  ui_calls: UiCall[];
  output_truncated: boolean;
  instructions: number;
  error: DebugError | null;
}

export interface FireOutcome {
  handlers: number;
  state: StateSnapshot;
  error?: DebugError;
}

export interface PointView {
  id: number;
  file: string;
  line: number;
  requested_line: number;
  moved: boolean;
}

export interface Version {
  id: string;
  author: string;
  date: number;
  subject: string;
}

export interface BlameLine {
  line: number;
  commit: string;
  author: string;
  date: number;
  subject: string;
  text: string;
}

export interface DiffLine {
  kind: "context" | "addition" | "deletion" | "no_newline";
  old_line: number | null;
  new_line: number | null;
  text: string;
}

export interface Hunk {
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
  section: string;
  lines: DiffLine[];
}

export interface FileDiff {
  path: string;
  original_path: string | null;
  change: string;
  binary: boolean;
  hunks: Hunk[];
}

export interface Diff {
  files: FileDiff[];
  truncated?: boolean;
}

function utf8Length(character: string): number {
  const code = character.codePointAt(0)!;
  return code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
}

/** A UTF-8 byte offset of the language service as a JavaScript string offset (UTF-16 units). */
export function byteToUnit(text: string, byte: number): number {
  if (byte <= 0) return 0;
  let bytes = 0;
  let units = 0;
  for (const character of text) {
    if (bytes >= byte) return units;
    const width = utf8Length(character);
    if (bytes + width > byte) return units;
    bytes += width;
    units += character.length;
  }
  return units;
}

export function unitToByte(text: string, unit: number): number {
  let bytes = 0;
  let units = 0;
  for (const character of text) {
    if (units >= unit) return bytes;
    if (units + character.length > unit) return bytes;
    bytes += utf8Length(character);
    units += character.length;
  }
  return bytes;
}

export function lineText(text: string, line: number): string {
  return text.split("\n")[line - 1] ?? "";
}

export function dateText(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString(language(), {
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function scriptName(file: string): string {
  const base = file.split("/").pop() ?? file;
  return base.replace(/\.ts$/, "");
}

export function compactScalar(scalar: Scalar): string {
  const value = scalar.value;
  if (scalar.kind === "nil") return "null";
  if (scalar.kind === "string" || scalar.kind === "symbol" || scalar.kind === "exception") return JSON.stringify(value);
  if (scalar.kind === "void") return "void";
  if (typeof value === "string") return value;
  return String(value);
}

export function snapshotPreview(snapshot: Snapshot): string {
  switch (snapshot.type) {
    case "scalar":
      return compactScalar(snapshot) + (snapshot.truncated ? "…" : "");
    case "cycle":
      return `↻ ${snapshot.id}`;
    case "limit":
      return snapshot.reason === "depth" ? "…" : `… (${snapshot.reason})`;
    case "object": {
      const kind = snapshot.name ? `${snapshot.kind} ${snapshot.name}` : snapshot.kind;
      const count = snapshot.items.length || snapshot.fields.length || snapshot.entries.length;
      return count ? `${kind} (${count}${snapshot.truncated ? "+" : ""})` : kind;
    }
  }
}

export interface DiffRow {
  left?: { line: number; text: string; kind: "same" | "removed" };
  right?: { line: number; text: string; kind: "same" | "added" };
}

/** Lines of the old and the new text, aligned, so both can show side by side. */
export function lineDiff(oldText: string, newText: string): { rows: DiffRow[]; changed: boolean } {
  const oldLines = oldText === "" ? [] : oldText.replace(/\n$/, "").split("\n");
  const newLines = newText === "" ? [] : newText.replace(/\n$/, "").split("\n");
  let prefix = 0;
  while (prefix < oldLines.length && prefix < newLines.length && oldLines[prefix] === newLines[prefix]) prefix++;
  let suffix = 0;
  while (
    suffix < oldLines.length - prefix &&
    suffix < newLines.length - prefix &&
    oldLines[oldLines.length - 1 - suffix] === newLines[newLines.length - 1 - suffix]
  ) suffix++;
  const a = oldLines.slice(prefix, oldLines.length - suffix);
  const b = newLines.slice(prefix, newLines.length - suffix);
  const rows: DiffRow[] = [];
  for (let index = 0; index < prefix; index++) {
    rows.push({
      left: { line: index + 1, text: oldLines[index]!, kind: "same" },
      right: { line: index + 1, text: newLines[index]!, kind: "same" },
    });
  }
  const middle = align(a, b);
  for (const row of middle) {
    const left = row.left ? { ...row.left, line: prefix + row.left.line + 1 } : undefined;
    const right = row.right ? { ...row.right, line: prefix + row.right.line + 1 } : undefined;
    rows.push({ left, right });
  }
  for (let index = 0; index < suffix; index++) {
    const fromEnd = oldLines.length - suffix + index;
    rows.push({
      left: { line: fromEnd + 1, text: oldLines[fromEnd]!, kind: "same" },
      right: { line: newLines.length - suffix + index + 1, text: newLines[newLines.length - suffix + index]!, kind: "same" },
    });
  }
  return { rows, changed: a.length > 0 || b.length > 0 };
}

function align(a: string[], b: string[]): DiffRow[] {
  if (a.length === 0 && b.length === 0) return [];
  const rows: DiffRow[] = [];
  const cells = (a.length + 1) * (b.length + 1);
  if (cells > 6_000_000) {
    // Too large for one table: show both halves one after the other.
    a.forEach((text, index) => rows.push({ left: { line: index, text, kind: "removed" } }));
    b.forEach((text, index) => rows.push({ right: { line: index, text, kind: "added" } }));
    return rows;
  }
  const width = b.length + 1;
  const table = new Int32Array(cells);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      table[i * width + j] = a[i] === b[j] ? table[(i + 1) * width + j + 1] + 1 : Math.max(table[(i + 1) * width + j], table[i * width + j + 1]);
    }
  }
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      rows.push({ left: { line: i, text: a[i]!, kind: "same" }, right: { line: j, text: b[j]!, kind: "same" } });
      i++;
      j++;
    } else if (j >= b.length || (i < a.length && table[(i + 1) * width + j] >= table[i * width + j + 1])) {
      rows.push({ left: { line: i, text: a[i]!, kind: "removed" } });
      i++;
    } else {
      rows.push({ right: { line: j, text: b[j]!, kind: "added" } });
      j++;
    }
  }
  // Pair a removed line with an added line beside it when they follow one another.
  const paired: DiffRow[] = [];
  for (let at = 0; at < rows.length; at++) {
    const row = rows[at]!;
    const next = rows[at + 1];
    if (row.left && !row.right && row.left.kind === "removed" && next?.right && !next.left) {
      paired.push({ left: row.left, right: next.right });
      at++;
    } else {
      paired.push(row);
    }
  }
  return paired;
}

export function kindLabel(kind: string): string {
  switch (kind.toLowerCase()) {
    case "function":
    case "method":
      return "function";
    case "const":
    case "variable":
    case "var":
    case "let":
    case "parameter":
    case "local var":
      return "variable";
    case "property":
    case "getter":
    case "setter":
    case "field":
      return "property";
    case "class":
      return "class";
    case "interface":
    case "type":
    case "type parameter":
    case "enum":
      return "type";
    case "keyword":
    case "primitive":
      return "keyword";
    case "module":
    case "namespace":
      return "namespace";
    default:
      return "text";
  }
}
