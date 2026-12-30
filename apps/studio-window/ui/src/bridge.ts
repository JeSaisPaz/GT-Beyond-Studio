// The way to the Studio's own commands. The window and a browser with the same page (tools/preview.py) differ only here.

export interface Problem {
  code: string;
  message: string;
  file?: string;
  line?: number;
  column?: number;
  key?: string;
  /** `good` only from the window itself: something went well. */
  severity?: "error" | "warning" | "good";
}

export interface Reply<T> {
  ok: boolean;
  command: string;
  value?: T;
  problems: Problem[];
}

export type Choice = { kind: "folder" | "file" | "save"; title: string; types?: string[] };

interface Tauri {
  core: { invoke<T>(command: string, fields?: Record<string, unknown>): Promise<T> };
  event: { listen<T>(event: string, heard: (event: { payload: T }) => void): Promise<unknown> };
}

const tauri = (window as unknown as { __TAURI__?: Tauri }).__TAURI__;

/** Runs a command of the Studio (`gtstudio --help` lists them). */
export async function call<T>(name: string, fields: object = {}): Promise<Reply<T>> {
  if (tauri) return tauri.core.invoke<Reply<T>>("call", { name, fields });
  const answer = await fetch(`/call/${name}`, { method: "POST", body: JSON.stringify(fields) });
  return (await answer.json()) as Reply<T>;
}

/** The bytes of a file of the open project. */
export async function bytes(file: string): Promise<ArrayBuffer> {
  if (tauri) return tauri.core.invoke<ArrayBuffer>("file_bytes", { file });
  const answer = await fetch(`/file/${file.split("/").map(encodeURIComponent).join("/")}`);
  if (!answer.ok) throw new Error(await answer.text());
  return answer.arrayBuffer();
}

/** The system's own dialog for a file or folder; null when the user leaves it. */
export async function choose(choice: Choice): Promise<string | null> {
  if (tauri) return tauri.core.invoke<string | null>("choose", { choice });
  return window.prompt(choice.title);
}

/** Several files at once; none when the user leaves the dialog. */
export async function chooseFiles(title: string, types: string[]): Promise<string[]> {
  if (tauri) return tauri.core.invoke<string[]>("choose_files", { title, types });
  return window.prompt(title)?.split("\n") ?? [];
}

/** A command of the window itself, not of the Studio; there is none in a browser. */
export async function native<T>(command: string, fields?: Record<string, unknown>): Promise<T> {
  if (!tauri) throw new Error("not in the window");
  return tauri.core.invoke<T>(command, fields);
}

export function onNative<T>(event: string, heard: (payload: T) => void): void {
  void tauri?.event.listen<T>(event, ({ payload }) => heard(payload));
}

/** Files let go over the window. */
export function onDrop(heard: (paths: string[]) => void): void {
  void tauri?.event.listen<{ paths: string[] }>("tauri://drag-drop", (event) => heard(event.payload.paths));
}

export const fromBase64 = (text: string): ArrayBuffer => Uint8Array.from(atob(text), (char) => char.charCodeAt(0)).buffer;
