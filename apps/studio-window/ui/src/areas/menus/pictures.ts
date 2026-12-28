// Small previews of the mod's own pictures, read through the Studio's file bridge and kept while they do not change.

import type { App } from "../../app.js";
import { h, icon } from "../../dom.js";

const urls = new Map<string, Promise<string | null>>();

/** A blob URL of `pictures/<name>.png`, or null when the mod has no such picture. */
export function pictureUrl(app: App, name: string | undefined): Promise<string | null> {
  if (!name) return Promise.resolve(null);
  const file = `pictures/${name}.png`;
  const entry = app.project.files.find((one) => one.file === file);
  if (!entry) return Promise.resolve(null);
  const key = `${entry.file}:${entry.size}:${entry.modified}`;
  let pending = urls.get(key);
  if (!pending) {
    pending = app.bytes(file)
      .then((bytes) => URL.createObjectURL(new Blob([bytes], { type: "image/png" })))
      .catch(() => null);
    urls.set(key, pending);
  }
  return pending;
}

/** An image of the picture; a quiet placeholder while it loads, and when the mod has no such picture. */
export function pictureImage(app: App, name: string | undefined, className = "menu-thumb"): HTMLElement {
  const box = h(`span.${className}.loading`, {}, icon("image"));
  if (!name) {
    box.className = `${className} missing`;
    return box;
  }
  void pictureUrl(app, name).then((url) => {
    if (!box.isConnected) return;
    if (!url) {
      box.className = `${className} missing`;
      box.title = name;
      return;
    }
    const img = h("img", { src: url, alt: name, draggable: "false" });
    box.className = className;
    box.replaceChildren(img);
  });
  return box;
}
