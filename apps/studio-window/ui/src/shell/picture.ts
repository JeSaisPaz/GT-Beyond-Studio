import { h } from "../dom.js";

/** Shows a PNG, given in base64, over the page but not in its way: a click anywhere closes it, and a button under that click works. */
export function showPicture(data: string, alt: string): void {
  document.querySelector("dialog.shot")?.remove();
  const dialog = h("dialog.shot", {}, h("img", { src: `data:image/png;base64,${data}`, alt }));
  document.body.append(dialog);
  const close = (event: Event) => {
    if (event instanceof KeyboardEvent && event.key !== "Escape") return;
    dialog.remove();
    document.removeEventListener("pointerdown", close, true);
    document.removeEventListener("keydown", close, true);
  };
  document.addEventListener("pointerdown", close, true);
  document.addEventListener("keydown", close, true);
  dialog.show();
}
