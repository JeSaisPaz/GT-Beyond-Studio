// The project on the left: what each area says is in it.

import type { App, Area, Selection, TreeNode } from "../app.js";
import { h, icon } from "../dom.js";

/** Rows the user opened or closed against what the area wanted. */
const turned = new Set<string>();

export function drawTree(app: App, areas: Area[], selection: Selection | null, redraw: () => void): HTMLElement[] {
  const row = (area: Area, node: TreeNode, depth: number): HTMLElement => {
    const path = `${area.id}/${node.id}`;
    const isOpen = !!node.children && !!node.closed === turned.has(path);
    const chosen = selection?.area === area.id && selection.id === node.id;
    const turn = (event: Event) => {
      event.stopPropagation();
      if (!turned.delete(path)) turned.add(path);
      redraw();
    };
    const line = h("div.row", {
      role: "treeitem", tabindex: 0, "data-key": path, "aria-selected": String(chosen), "aria-expanded": node.children ? String(isOpen) : undefined,
      onclick: () => app.select(area.id, node.id),
      onkeydown: (event: KeyboardEvent) => {
        if (event.key === "Enter" || event.key === " ") app.select(area.id, node.id);
        else if (node.children && ((event.key === "ArrowRight" && !isOpen) || (event.key === "ArrowLeft" && isOpen))) turn(event);
        else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          const all = [...document.querySelectorAll<HTMLElement>(".tree .row")];
          all[all.indexOf(line) + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
        } else return;
        event.preventDefault();
      },
    }, node.children ? h("span.turn", { onclick: turn }, icon(isOpen ? "chevron-down" : "chevron-right")) : h("span.turn"),
    icon(node.icon), h("span.name", { title: node.label }, node.label), node.note ? h("em", {}, node.note) : null);
    line.style.setProperty("--depth", String(depth));
    if (node.wrong) line.classList.add("wrong");
    return h("div", { role: "group" }, line, ...(isOpen ? node.children!.map((child) => row(area, child, depth + 1)) : []));
  };
  return areas.flatMap((area) => (area.tree?.(app) ?? []).map((node) => row(area, node, 0)));
}
