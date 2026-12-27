/**
 * GT Beyond Studio window screen (M1 shell). Vanilla TS, tsc alone, no bundler (as the launcher).
 * Every mutation invokes the same studio-core operations as the CLI and the MCP server (design 4).
 */

interface TauriCore {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
}
declare global {
  interface Window {
    __TAURI__?: { core: TauriCore };
  }
}

interface CarInfo {
  id: number;
  name: string;
  brand: string;
  price: number;
  power: number;
  weight: number;
  defaulted: string[];
}

interface ProjectInfo {
  path: string;
  mod_toml: string | null;
  studio_toml: string | null;
  cars: CarInfo[];
}

interface StudioResponse {
  ok: boolean;
  command: string;
  op?: string;
  files?: string[];
  diagnostics?: { code: string; message: string; file?: string }[];
}

const invoke = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
  const tauri = window.__TAURI__;
  if (!tauri) return Promise.reject(new Error("not running inside the Tauri window"));
  return tauri.core.invoke<T>(cmd, args);
};

let projectPath = "";
let project: ProjectInfo | null = null;
let selectedCar: number | null = null;

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;
const input = (id: string): HTMLInputElement => $(id) as HTMLInputElement;

function logHistory(entry: string): void {
  const li = document.createElement("li");
  li.textContent = `${new Date().toLocaleTimeString()} ${entry}`;
  $("history-list").prepend(li);
}

function showWorkspace(name: string): void {
  document.querySelectorAll("#workspaces button").forEach((b) => {
    b.classList.toggle("active", (b as HTMLElement).dataset.ws === name);
  });
  document.querySelectorAll(".workspace").forEach((w) => {
    w.classList.toggle("active", (w as HTMLElement).dataset.ws === name);
  });
}

async function openProject(path: string): Promise<void> {
  const info = await invoke<ProjectInfo>("project_info", { project: path });
  projectPath = path;
  project = info;
  input("project-path").value = path;
  renderTree();
  renderCars();
  logHistory(`open ${path}`);
}

function renderTree(): void {
  const body = $("tree-body");
  body.innerHTML = "";
  if (!project) {
    body.innerHTML = '<p class="dim">No project open.</p>';
    return;
  }
  const ul = document.createElement("ul");
  const root = document.createElement("li");
  root.textContent = project.path.split(/[\\/]/).pop() ?? project.path;
  ul.appendChild(root);
  const cars = document.createElement("li");
  cars.textContent = `cars (${project.cars.length})`;
  const carList = document.createElement("ul");
  for (const car of project.cars) {
    const li = document.createElement("li");
    li.textContent = `${car.id} ${car.name}`;
    li.onclick = () => selectCar(car.id);
    carList.appendChild(li);
  }
  cars.appendChild(carList);
  ul.appendChild(cars);
  body.appendChild(ul);
}

function renderCars(): void {
  const tbody = $("cars").querySelector("tbody")!;
  tbody.innerHTML = "";
  if (!project) return;
  for (const car of project.cars) {
    const tr = document.createElement("tr");
    tr.dataset.id = String(car.id);
    if (car.id === selectedCar) tr.classList.add("selected");
    tr.innerHTML = `
      <td>${car.id}</td><td>${escapeHtml(car.name)}</td><td>${escapeHtml(car.brand)}</td>
      <td><input data-field="price" type="number" value="${car.price}"></td>
      <td><input data-field="power" type="number" value="${car.power}"></td>
      <td><input data-field="weight" type="number" value="${car.weight}"></td>
      <td class="dim">${car.defaulted.join(", ") || "—"}</td>
      <td><button data-apply="${car.id}">Apply</button></td>`;
    tbody.appendChild(tr);
  }
  tbody.querySelectorAll("button[data-apply]").forEach((b) => {
    b.addEventListener("click", () => void applyCarData(Number((b as HTMLElement).dataset.apply)));
  });
  tbody.querySelectorAll("tr").forEach((tr) => {
    tr.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).tagName === "INPUT") return;
      selectCar(Number((tr as HTMLElement).dataset.id));
    });
  });
}

function selectCar(id: number): void {
  selectedCar = id;
  renderCars();
  const car = project?.cars.find((c) => c.id === id);
  $("properties-body").innerHTML = car
    ? `<p><b>${escapeHtml(car.name)}</b></p><p class="dim">id ${car.id} · ${escapeHtml(car.brand)}</p>
       <p>price ${car.price} · power ${car.power} · weight ${car.weight}</p>
       <p class="dim">defaults: ${car.defaulted.join(", ") || "none"}</p>`
    : '<p class="dim">Select a car in the Data workspace.</p>';
}

async function applyCarData(id: number): Promise<void> {
  const tr = $("cars").querySelector(`tr[data-id="${id}"]`)!;
  for (const field of ["price", "power", "weight"]) {
    const fieldInput = tr.querySelector(`input[data-field="${field}"]`) as HTMLInputElement;
    const value = Number(fieldInput.value);
    const op = { op: "set_car_data", car: id, field, value };
    const res = await invoke<StudioResponse>("op", { project: projectPath, json: JSON.stringify(op) });
    logHistory(`${res.ok ? "ok" : "FAIL"} set_car_data ${id}.${field}=${value}${res.diagnostics?.length ? ` (${res.diagnostics[0].code})` : ""}`);
  }
  await openProject(projectPath);
  selectCar(id);
}

async function runScriptCommand(cmd: "check" | "build"): Promise<void> {
  const out = await invoke<string>(cmd, { project: projectPath });
  $("script-output").textContent = out;
  try {
    const res = JSON.parse(out) as StudioResponse & { diagnostics?: { code: string; message: string }[] };
    logHistory(`${cmd} ${res.ok === false ? "FAIL" : "ok"}${res.diagnostics?.length ? ` (${res.diagnostics.length} diagnostics)` : ""}`);
  } catch {
    logHistory(`${cmd} ran`);
  }
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

window.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll("#workspaces button").forEach((b) => {
    b.addEventListener("click", () => showWorkspace((b as HTMLElement).dataset.ws!));
  });
  $("open-project").addEventListener("click", () => {
    const path = input("project-path").value.trim();
    if (path) void openProject(path).catch((e) => logHistory(`open failed: ${e}`));
  });
  $("new-project").addEventListener("click", () => {
    void (async () => {
      const dir = input("new-dir").value.trim();
      const id = input("new-id").value.trim();
      if (!dir || !id) return;
      const res = await invoke<StudioResponse>("new_project", { dir, id });
      logHistory(`new ${id} ${res.ok ? "ok" : "FAIL"}`);
      if (res.ok) await openProject(dir);
    })();
  });
  $("script-check").addEventListener("click", () => void runScriptCommand("check"));
  $("script-build").addEventListener("click", () => void runScriptCommand("build"));
});

export {};
