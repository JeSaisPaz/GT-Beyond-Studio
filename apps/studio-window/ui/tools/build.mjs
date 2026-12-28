// Makes the window's page in dist/: TypeScript through tsc, the texts and styles beside it, three.js as it comes.
// build.rs of the window runs it, and `npm run build`.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ui = dirname(dirname(fileURLToPath(import.meta.url)));
const dist = join(ui, "dist");
rmSync(dist, { recursive: true, force: true });
const tsc = join(ui, "node_modules/typescript/bin/tsc");
const compiled = spawnSync(process.execPath, [tsc, "-p", join(ui, "tsconfig.json")], { stdio: "inherit" });
if (compiled.status !== 0) process.exit(1);

/** Every file under `folder`, relative to it. */
const files = (folder) => readdirSync(folder, { recursive: true }).filter((f) => statSync(join(folder, f)).isFile());
const src = join(ui, "src");
for (const file of files(src)) {
  if (/\.(json|css)$/.test(file)) {
    mkdirSync(dirname(join(dist, file)), { recursive: true });
    cpSync(join(src, file), join(dist, file));
  }
}
for (const folder of ["fonts", "icons"]) cpSync(join(ui, folder), join(dist, folder), { recursive: true });
cpSync(join(ui, "index.html"), join(dist, "index.html"));

// three.js: only the modules that ours reach, so the program does not carry the rest.
const three = join(ui, "node_modules/three");
const seen = new Set();
const take = (path) => {
  if (seen.has(path)) return;
  seen.add(path);
  const target = join(dist, "three", relative(three, path));
  mkdirSync(dirname(target), { recursive: true });
  const text = readFileSync(path, "utf8");
  writeFileSync(target, text);
  for (const [, from] of text.matchAll(/(?:from|import)\s+['"](\.[^'"]+)['"]/g)) take(join(dirname(path), from));
};
take(join(three, "build/three.module.js"));
for (const file of files(dist).filter((f) => f.endsWith(".js") && !f.startsWith("three"))) {
  for (const [, name] of readFileSync(join(dist, file), "utf8").matchAll(/from\s+["']three\/addons\/([^"']+)["']/g)) {
    take(join(three, "examples/jsm", name));
  }
}
cpSync(join(three, "LICENSE"), join(dist, "three/LICENSE"));

// CodeMirror and its dependencies: the import map says where each one lives; copy what it names under /vendor/.
const page = readFileSync(join(ui, "index.html"), "utf8");
const imports = JSON.parse(page.match(/<script type="importmap">([\s\S]*?)<\/script>/)[1]).imports;
const licences = new Set();
for (const [name, where] of Object.entries(imports)) {
  if (!where.startsWith("/vendor/")) continue;
  const from = join(ui, "node_modules", where.slice(8));
  const target = join(dist, where);
  mkdirSync(dirname(target), { recursive: true });
  cpSync(from, target);
  const owner = name.split("/").length > 1 && name.startsWith("@") ? name.split("/").slice(0, 2).join("/") : name.split("/")[0];
  const licence = join(ui, "node_modules", owner, "LICENSE");
  if (existsSync(licence)) licences.add(`${owner}\n${readFileSync(licence, "utf8")}\n`);
}
if (licences.size) {
  mkdirSync(join(dist, "vendor"), { recursive: true });
  writeFileSync(join(dist, "vendor/LICENSES.txt"), [...licences].sort().join("\n"));
}
