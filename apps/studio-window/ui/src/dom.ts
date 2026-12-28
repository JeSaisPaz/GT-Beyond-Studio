// Small helpers to build a page without a framework.

export type Child = Node | string | null | undefined | false;

type Attributes = Record<string, string | number | boolean | undefined | ((event: never) => void)>;

/** `h("button.small", { title: "x", onclick: go }, "Text")`: an element with classes, attributes, handlers and children. */
export function h<K extends keyof HTMLElementTagNameMap>(name: K | `${K}.${string}`, attributes: Attributes = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const [tag, ...classes] = name.split(".");
  const element = document.createElement(tag!) as HTMLElementTagNameMap[K];
  if (classes.length) element.className = classes.join(" ");
  for (const [key, value] of Object.entries(attributes)) {
    if (typeof value === "function") element.addEventListener(key.slice(2), value as EventListener);
    else if (value === true) element.setAttribute(key, "");
    else if (value !== undefined && value !== false) element.setAttribute(key, String(value));
  }
  element.append(...children.filter((child): child is Node | string => child !== null && child !== undefined && child !== false));
  return element;
}

/** An icon of `icons/`, in the colour of the text around it. */
export function icon(name: string): HTMLElement {
  const mark = h("span.icon", { "aria-hidden": "true" });
  mark.style.setProperty("--icon", `url("/icons/${name}.svg")`);
  return mark;
}

/** What a field held when it last told a change; before that it is the value it began with. */
const told = new WeakMap<EventTarget, string>();
/** What shall stand in an element once the word that is being put together there is done (Chinese input). */
const later = new Map<HTMLElement, Child[]>();
let composing = false;
document.addEventListener("change", (event) => told.set(event.target!, (event.target as HTMLInputElement).value), true);
document.addEventListener("compositionstart", () => (composing = true));
document.addEventListener("compositionend", () => {
  composing = false;
  const all = [...later];
  later.clear();
  for (const [element, children] of all) fill(element, ...children);
});

/**
 * Puts `children` in place of what `element` holds. The field with the same `data-key` keeps the focus, and what is being
 * typed there stays: something else may be the reason for drawing anew.
 */
export function fill(element: HTMLElement, ...children: Child[]): void {
  const old = element.contains(document.activeElement) ? (document.activeElement as HTMLElement) : null;
  const text = old instanceof HTMLTextAreaElement || (old instanceof HTMLInputElement && /^(text|search|number)$/.test(old.type)) ? old : null;
  if (text && composing) return void later.set(element, children);
  later.delete(element);
  const key = old?.dataset.key;
  const typed = text && text.value !== (told.get(text) ?? text.defaultValue) ? text.value : null;
  const caret = text && text.type !== "number" ? [text.selectionStart, text.selectionEnd] : null;
  element.replaceChildren(...children.filter((child): child is Node | string => !!child));
  if (!key) return;
  const now = element.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`);
  now?.focus();
  if (!text || !(now instanceof HTMLInputElement || now instanceof HTMLTextAreaElement)) return;
  if (typed !== null && typed !== now.value) {
    now.value = typed;
    // The browser does not count this as typed, so leaving the field would not tell the change.
    now.addEventListener("blur", () => {
      if (now.isConnected && now.value === typed && !told.has(now)) now.dispatchEvent(new Event("change", { bubbles: true }));
    }, { once: true });
  }
  if (caret && now.type !== "number") now.setSelectionRange(caret[0]!, caret[1]!);
}
