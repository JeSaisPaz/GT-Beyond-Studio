#!/usr/bin/env node
// JSON-lines TypeScript + GTTS language service. Edit offsets are UTF-8 bytes; line/column is UTF-16.
import { closeSync, constants, fstatSync, lstatSync, openSync, readSync, readdirSync, realpathSync } from 'node:fs';
import { basename, dirname, extname, isAbsolute, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import readline from 'node:readline';

const MAX_FILE_BYTES = 4 * 1024 * 1024;
const MAX_PROJECT_BYTES = 32 * 1024 * 1024;
const MAX_FILES = 512;
const MAX_MOD_BYTES = 1024 * 1024;
const MAX_REQUEST_BYTES = 6 * MAX_FILE_BYTES + 64 * 1024;

class RequestError extends Error {
  constructor(code, message) { super(message); this.code = code; }
}

function argumentsOf(argv) {
  const out = {};
  for (let index = 0; index < argv.length; index += 2) {
    const key = argv[index];
    if (!['--project', '--compiler', '--declarations'].includes(key) || !argv[index + 1]) {
      throw new Error('usage: server.mjs --project DIR --compiler tools/gtts --declarations DIR');
    }
    out[key.slice(2)] = resolve(argv[index + 1]);
  }
  if (!out.project || !out.compiler || !out.declarations) throw new Error('project, compiler and declarations are required');
  return out;
}

const args = argumentsOf(process.argv.slice(2));
const compilerDir = args.compiler;
const importCompiler = (path) => import(pathToFileURL(resolve(compilerDir, path)).href);
const { ts, createFrontEnd, checkSubset, typescriptDiagnostics, CompileError } = await importCompiler('compiler/subset.mjs');
const { inOrder, join } = await importCompiler('compiler/files.mjs');
const { lowerModule } = await importCompiler('compiler/lower.mjs');
const { classNames, collectWrites } = await importCompiler('compiler/places.mjs');
const { parseModToml } = await importCompiler('lib/check.mjs');

const project = realpathSync(args.project);
const scriptsRoot = resolve(project, 'scripts');
const label = (file) => relative(project, file).replaceAll('\\', '/');
const inside = (root, file) => {
  const rel = relative(root, file);
  return rel === '' || (!rel.startsWith(`..${sep}`) && rel !== '..' && !isAbsolute(rel));
};

function assertSafeComponents(root, absolute, allowMissing = false) {
  if (!inside(root, absolute)) throw new Error('path leaves the project');
  let current = root;
  for (const part of relative(root, absolute).split(sep).filter(Boolean)) {
    current = resolve(current, part);
    let stat;
    try { stat = lstatSync(current); } catch (error) {
      if (allowMissing && error.code === 'ENOENT') return;
      throw error;
    }
    if (stat.isSymbolicLink()) throw new Error(`symbolic link is not followed: ${label(current)}`);
  }
}

function readRegularFile(path, maxBytes) {
  const before = lstatSync(path);
  if (before.isSymbolicLink() || !before.isFile()) throw new Error('only regular files are read');
  if (before.size > maxBytes) throw new Error(`file is larger than ${maxBytes} bytes`);
  const descriptor = openSync(path, constants.O_RDONLY | (constants.O_NONBLOCK || 0));
  try {
    const opened = fstatSync(descriptor);
    if (!opened.isFile()) throw new Error('only regular files are read');
    if (opened.size > maxBytes) throw new Error(`file is larger than ${maxBytes} bytes`);
    const buffer = Buffer.allocUnsafe(maxBytes + 1);
    let total = 0;
    while (total <= maxBytes) {
      const count = readSync(descriptor, buffer, total, maxBytes + 1 - total, null);
      if (count === 0) break;
      total += count;
    }
    if (total > maxBytes) throw new Error(`file is larger than ${maxBytes} bytes`);
    const text = buffer.toString('utf8', 0, total);
    if (Buffer.byteLength(text) > maxBytes) throw new Error('file is not valid UTF-8 within the size limit');
    return text;
  } finally {
    closeSync(descriptor);
  }
}

function optionalRead(path, maxBytes) {
  try { return readRegularFile(path, maxBytes); } catch (error) {
    if (error.code === 'ENOENT') return null;
    throw error;
  }
}

const declarationPaths = [resolve(args.declarations, 'gtts-lib.d.ts'), resolve(args.declarations, 'gtts.d.ts')];
const declarationText = new Map(declarationPaths.map((path) => [path, readRegularFile(path, MAX_FILE_BYTES)]));

function apiManifest() {
  const path = resolve(args.declarations, 'gtts-manifest.json');
  const api = JSON.parse(readRegularFile(path, MAX_FILE_BYTES));
  const modules = {};
  for (const mod of api.modules || []) {
    const types = new Set((mod.types || []).map((type) => type.name));
    if (mod.resultType) {
      types.add(mod.resultType);
      types.add(mod.resultType.replace(/Result$/, 'Ok'));
      types.add(mod.resultType.replace(/Result$/, 'Error'));
    }
    if (mod.errorCodeType) types.add(mod.errorCodeType);
    modules[mod.id] = {
      id: mod.id,
      permissions: mod.permissions || [],
      unsafe: Boolean(mod.unsafe),
      types: [...types],
      functions: (mod.functions || []).map((fn) => ({ name: fn.name, native: fn.native, errorCodes: fn.errors || [] })),
    };
  }
  return { apiVersion: api.apiVersion, nativeTable: api.nativeTable, modules, permissions: [] };
}

const gtts = apiManifest();
let modTomlDiagnostic = null;
let modUnsafe = false;
try {
  const text = optionalRead(resolve(project, 'mod.toml'), MAX_MOD_BYTES);
  if (text !== null) {
    const info = parseModToml(text);
    gtts.permissions = info.permissions;
    modUnsafe = info.unsafe;
  }
} catch (error) {
  modTomlDiagnostic = { file: 'mod.toml', line: 1, col: 1, code: 'MOD_TOML', message: String(error.message || error) };
}

let disk = new Map();
let overlays = new Map();
let version = 0;
let scanDiagnostics = [];
let lastActive = null;

function inputFile(file) {
  if (typeof file !== 'string' || !file) throw new RequestError('INVALID_REQUEST', 'file is required');
  if (isAbsolute(file) || file.includes('\\') || /^[A-Za-z]:/.test(file) ||
      file.split('/').some((part) => !part || part === '.' || part === '..')) {
    throw new RequestError('INVALID_FILE', 'file must be a project-relative path with /');
  }
  const absolute = resolve(project, file);
  if (!inside(scriptsRoot, absolute) || extname(absolute) !== '.ts') {
    throw new RequestError('INVALID_FILE', 'scripts must be .ts files inside the project scripts folder');
  }
  try {
    assertSafeComponents(project, scriptsRoot);
    if (!lstatSync(scriptsRoot).isDirectory()) throw new Error('scripts is not a regular directory');
    assertSafeComponents(project, absolute, true);
    let stat = null;
    try { stat = lstatSync(absolute); } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
    if (stat) {
      if (stat.isSymbolicLink() || !stat.isFile()) throw new Error('only regular script files are read');
      if (stat.size > MAX_FILE_BYTES) throw new Error('script is larger than 4 MiB');
    } else if (!lstatSync(dirname(absolute)).isDirectory()) {
      throw new Error('script parent is not a regular directory');
    }
  } catch (error) {
    throw new RequestError('INVALID_FILE', String(error.message || error));
  }
  return absolute;
}

function diagnostic(file, code, message) {
  return { file: label(file), line: 1, col: 1, code, message };
}

function readScript(file) {
  assertSafeComponents(project, file);
  return readRegularFile(file, MAX_FILE_BYTES);
}

function scan() {
  disk = new Map();
  scanDiagnostics = modTomlDiagnostic ? [modTomlDiagnostic] : [];
  let total = 0;
  let count = 0;
  let rootError = null;
  try {
    assertSafeComponents(project, scriptsRoot);
    if (!lstatSync(scriptsRoot).isDirectory()) throw new Error('scripts is not a regular directory');
  } catch (error) {
    rootError = error;
    scanDiagnostics.push(diagnostic(scriptsRoot, 'READ_ERROR', String(error.message || error)));
  }
  const walk = (directory) => {
    let entries;
    try { entries = readdirSync(directory, { withFileTypes: true }); } catch (error) {
      scanDiagnostics.push(diagnostic(directory, 'READ_ERROR', error.message));
      return;
    }
    for (const entry of entries) {
      if (count >= MAX_FILES || total >= MAX_PROJECT_BYTES) {
        scanDiagnostics.push({ file: label(directory), line: 1, col: 1, code: 'PROJECT_TOO_LARGE', message: 'script editor limits are 512 files and 32 MiB' });
        return;
      }
      const path = resolve(directory, entry.name);
      if (entry.isSymbolicLink()) continue;
      if (entry.isDirectory()) { walk(path); continue; }
      if (!entry.isFile() || extname(path) !== '.ts') continue;
      count += 1;
      try {
        const stat = lstatSync(path);
        if (total + stat.size > MAX_PROJECT_BYTES) {
          scanDiagnostics.push({ file: label(directory), line: 1, col: 1, code: 'PROJECT_TOO_LARGE', message: 'script editor limits are 512 files and 32 MiB' });
          return;
        }
        const text = readScript(path);
        total += Buffer.byteLength(text);
        disk.set(path, { text, version: ++version });
      } catch (error) {
        scanDiagnostics.push(diagnostic(path, 'READ_ERROR', error.message));
      }
    }
  };
  if (!rootError) walk(scriptsRoot);
  lastActive = disk.keys().next().value || null;
}
scan();

function textOf(file) {
  const absolute = resolve(file);
  if (overlays.has(absolute)) return overlays.get(absolute).text;
  if (disk.has(absolute)) return disk.get(absolute).text;
  return declarationText.get(absolute);
}

function versionOf(file) {
  const absolute = resolve(file);
  return String(overlays.get(absolute)?.version || disk.get(absolute)?.version || 0);
}

const options = {
  noEmit: true,
  noLib: true,
  strict: true,
  skipLibCheck: true,
  target: ts.ScriptTarget.ES2020,
  module: ts.ModuleKind.ESNext,
  allowImportingTsExtensions: true,
  moduleResolution: ts.ModuleResolutionKind.Node10,
  types: [],
};

const host = {
  getScriptFileNames: () => [...new Set([...declarationPaths, ...disk.keys(), ...overlays.keys()])],
  getScriptVersion: versionOf,
  getScriptSnapshot: (file) => {
    const text = textOf(file);
    return text === undefined ? undefined : ts.ScriptSnapshot.fromString(text);
  },
  getCurrentDirectory: () => project,
  getCompilationSettings: () => options,
  getDefaultLibFileName: () => declarationPaths[0],
  getNewLine: () => '\n',
  useCaseSensitiveFileNames: () => ts.sys.useCaseSensitiveFileNames,
  fileExists: (file) => textOf(file) !== undefined,
  readFile: (file) => textOf(file),
  readDirectory: () => [],
  directoryExists: (directory) => [project, scriptsRoot].includes(resolve(directory)),
  getDirectories: () => [],
  resolveModuleNames: (names, containing) => names.map((name) => {
    if (!name.startsWith('.')) return undefined;
    const path = resolve(dirname(containing), name.replace(/(\.[tj]s)?$/, '.ts'));
    if (!inside(scriptsRoot, path) || textOf(path) === undefined) return undefined;
    return { resolvedFileName: path, extension: ts.Extension.Ts };
  }),
};
const service = ts.createLanguageService(host, ts.createDocumentRegistry());

function sourceFile(file) {
  const source = service.getProgram()?.getSourceFile(file);
  if (!source) throw new RequestError('INVALID_FILE', `TypeScript cannot read ${label(file)}`);
  return source;
}

function byteOffsetToJs(text, offset) {
  if (!Number.isInteger(offset) || offset < 0) {
    throw new RequestError('INVALID_POSITION', 'offset must be a non-negative UTF-8 byte offset');
  }
  let bytes = 0;
  let units = 0;
  for (const character of text) {
    if (bytes === offset) return units;
    const width = Buffer.byteLength(character);
    if (bytes + width > offset) throw new RequestError('INVALID_POSITION', 'offset splits a UTF-8 character');
    bytes += width;
    units += character.length;
  }
  if (bytes === offset) return units;
  throw new RequestError('INVALID_POSITION', 'offset is past the end of the file');
}

const jsOffsetToByte = (text, offset) => Buffer.byteLength(text.slice(0, offset));

function offsetAt(file, params) {
  const source = sourceFile(file);
  if (params.offset !== undefined) return byteOffsetToJs(source.text, params.offset);
  const { line, column } = params;
  if (!Number.isInteger(line) || !Number.isInteger(column) || line < 1 || column < 1) {
    throw new RequestError('INVALID_POSITION', 'line and column are one-based positive integers');
  }
  const starts = source.getLineStarts();
  if (line > starts.length) throw new RequestError('INVALID_POSITION', 'line is past the end of the file');
  const start = starts[line - 1];
  const end = line < starts.length ? starts[line] - 1 : source.text.length;
  const offset = start + column - 1;
  if (offset > end) throw new RequestError('INVALID_POSITION', 'column is past the end of the line');
  return offset;
}

function location(file, span) {
  const absolute = resolve(file);
  const source = sourceFile(absolute);
  return {
    file: declarationText.has(absolute) ? `types/${basename(absolute)}` : label(absolute),
    start: jsOffsetToByte(source.text, span.start),
    end: jsOffsetToByte(source.text, span.start + span.length),
  };
}

function paramsOf(request) {
  return request.params && typeof request.params === 'object' && !Array.isArray(request.params) ? request.params : {};
}

function update(params) {
  const file = inputFile(params.file);
  if (typeof params.text !== 'string') throw new RequestError('INVALID_REQUEST', 'text is required');
  if (Buffer.byteLength(params.text) > MAX_FILE_BYTES) throw new RequestError('FILE_TOO_LARGE', 'unsaved text is larger than 4 MiB');
  overlays.set(file, { text: params.text, version: ++version });
  lastActive = file;
  return { version: versionOf(file) };
}

function completion(params) {
  const file = inputFile(params.file);
  const offset = offsetAt(file, params);
  const info = service.getCompletionsAtPosition(file, offset, {
    includeCompletionsWithInsertText: true,
    includeCompletionsForImportStatements: true,
  });
  return {
    is_incomplete: info?.isIncomplete || false,
    items: (info?.entries || []).map((entry) => ({
      label: entry.name,
      kind: entry.kind,
      sort_text: entry.sortText,
      insert_text: entry.insertText || entry.name,
      ...(entry.source ? { source: entry.source } : {}),
      ...(entry.replacementSpan ? { replacement: location(file, entry.replacementSpan) } : {}),
    })),
  };
}

function hover(params) {
  const file = inputFile(params.file);
  const info = service.getQuickInfoAtPosition(file, offsetAt(file, params));
  if (!info) return null;
  return {
    ...location(file, info.textSpan),
    kind: info.kind,
    text: ts.displayPartsToString(info.displayParts),
    documentation: ts.displayPartsToString(info.documentation),
  };
}

function signatureHelp(params) {
  const file = inputFile(params.file);
  const info = service.getSignatureHelpItems(file, offsetAt(file, params), undefined);
  if (!info) return { items: [] };
  return {
    active_signature: info.activeSignature,
    active_parameter: info.activeParameter,
    items: info.items.map((item) => ({
      prefix: ts.displayPartsToString(item.prefixDisplayParts),
      parameters: item.parameters.map((parameter) => ({
        name: ts.displayPartsToString(parameter.displayParts),
        documentation: ts.displayPartsToString(parameter.documentation),
      })),
      suffix: ts.displayPartsToString(item.suffixDisplayParts),
      documentation: ts.displayPartsToString(item.documentation),
    })),
  };
}

function definition(params) {
  const file = inputFile(params.file);
  const definitions = service.getDefinitionAtPosition(file, offsetAt(file, params)) || [];
  return { locations: definitions.map((item) => location(item.fileName, item.textSpan)) };
}

function rename(params) {
  if (typeof params.new_name !== 'string' || !params.new_name || /[\r\n]/.test(params.new_name) || params.new_name.length > 256) {
    throw new RequestError('INVALID_REQUEST', 'new_name must be one line of at most 256 characters');
  }
  const file = inputFile(params.file);
  const locations = service.findRenameLocations(file, offsetAt(file, params), false, false, false) || [];
  return { edits: locations.map((item) => ({
    ...location(item.fileName, item.textSpan),
    text: params.new_name,
  })) };
}

function frontEnd(file, program) {
  const make = (absolute) => ({
    program,
    sourceFile: program.getSourceFile(absolute),
    fileLabel: label(absolute),
    absInput: absolute,
    absLib: declarationPaths[0],
    absLibs: declarationPaths,
    options: program.getCompilerOptions(),
    own: [],
  });
  const root = make(file);
  root.own = [...disk.keys(), ...overlays.keys()].filter((path) => path !== file).map(make);
  return root;
}

function compilerDiagnostics(file) {
  const program = service.getProgram();
  if (!program) throw new RequestError('NOT_READY', 'TypeScript is not ready');
  const root = frontEnd(file, program);
  const files = inOrder(root).filter((item) => item.sourceFile);
  const diagnostics = [];
  for (const item of files) {
    const found = checkSubset(item.sourceFile, item.fileLabel, { mode: 'mod' });
    const refused = new Set(found.map((item) => `${item.line}:${item.col}`));
    diagnostics.push(...found, ...typescriptDiagnostics(item).filter((item) => !refused.has(`${item.line}:${item.col}`)));
  }
  if (diagnostics.length) return { diagnostics, warnings: [] };

  let lowerFile = files.at(-1);
  let where = null;
  if (files.length > 1) {
    const joined = join(files);
    if (joined.diagnostics.length) return { diagnostics: joined.diagnostics, warnings: [] };
    where = joined.where;
    const joinedFrontEnd = createFrontEnd(file, joined.text, declarationPaths, label(file), { noLib: true, root: scriptsRoot });
    const typed = typescriptDiagnostics(joinedFrontEnd).map((item) => ({ ...item, ...where(item.line) }));
    if (typed.length) return { diagnostics: typed, warnings: [] };
    lowerFile = joinedFrontEnd;
  }
  const placed = (item) => where && item.line ? { ...item, ...where(item.line) } : item;
  const warnings = [];
  try {
    const checker = lowerFile.program.getTypeChecker();
    lowerModule(lowerFile.sourceFile, lowerFile.fileLabel, label(file), {
      warnings,
      mode: 'mod',
      gtts,
      unsafe: modUnsafe,
      part: false,
      checker,
      writes: collectWrites([lowerFile.sourceFile], checker),
      ...classNames([lowerFile.sourceFile]),
    });
  } catch (error) {
    if (error instanceof CompileError) diagnostics.push(...error.diagnostics.map(placed));
    else diagnostics.push({ file: label(file), line: 1, col: 1, code: 'INTERNAL', message: String(error.message || error) });
  }
  return { diagnostics: diagnostics.map(placed), warnings: warnings.map(placed) };
}

function diagnostics(params) {
  const problem = (item, severity) => ({
    code: item.code,
    message: item.message,
    file: item.file ?? null,
    line: item.line ?? null,
    column: item.column ?? item.col ?? null,
    severity,
  });
  const file = params.file === undefined ? lastActive : inputFile(params.file);
  if (!file) return { diagnostics: scanDiagnostics.map((item) => problem(item, 'error')), warnings: [] };
  lastActive = file;
  const own = compilerDiagnostics(file);
  const all = [...scanDiagnostics, ...own.diagnostics];
  const seen = new Set();
  const unique = all.filter((item) => {
    const key = `${item.file}:${item.line}:${item.col}:${item.code}:${item.message}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
  return {
    diagnostics: unique.map((item) => problem(item, 'error')),
    warnings: own.warnings.map((item) => problem(item, 'warning')),
  };
}

const queries = { completion, hover, signatureHelp, definition, rename, diagnostics };
let arrival = 0;
const send = (value) => process.stdout.write(JSON.stringify(value) + '\n');
const failure = (id, code, message) => send({ id, ok: false, error: { code, message } });

async function query(request, sequence) {
  // Yield once so queries written together coalesce; the newest one does the work.
  await new Promise((resolvePromise) => setImmediate(resolvePromise));
  if (sequence !== arrival) { failure(request.id, 'CANCELLED', 'cancelled by a newer request'); return; }
  try {
    const result = queries[request.method](paramsOf(request));
    if (sequence !== arrival) failure(request.id, 'CANCELLED', 'cancelled by a newer request');
    else send({ id: request.id, ok: true, result });
  } catch (error) {
    failure(request.id, error.code || 'LANGUAGE_ERROR', String(error.message || error));
  }
}

function oversizedId(line) {
  const match = /"id"\s*:\s*("(?:\\.|[^"\\])*"|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/.exec(line.slice(0, 4096));
  if (!match) return null;
  try {
    const id = JSON.parse(match[1]);
    return ['string', 'number'].includes(typeof id) ? id : null;
  } catch {
    return null;
  }
}

const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on('line', (line) => {
  if (Buffer.byteLength(line) > MAX_REQUEST_BYTES) {
    failure(oversizedId(line), 'REQUEST_TOO_LARGE', `request is larger than ${MAX_REQUEST_BYTES} bytes`);
    return;
  }
  let request;
  try { request = JSON.parse(line); } catch (error) { failure(null, 'INVALID_JSON', error.message); return; }
  if (!request || !['string', 'number'].includes(typeof request.id) || typeof request.method !== 'string') {
    failure(request?.id ?? null, 'INVALID_REQUEST', 'an id and method are required');
    return;
  }
  const sequence = ++arrival;
  if (request.method === 'update') {
    try { send({ id: request.id, ok: true, result: update(paramsOf(request)) }); }
    catch (error) { failure(request.id, error.code || 'LANGUAGE_ERROR', String(error.message || error)); }
  } else if (request.method === 'reload') {
    try { scan(); send({ id: request.id, ok: true, result: { files: disk.size } }); }
    catch (error) { failure(request.id, 'LANGUAGE_ERROR', String(error.message || error)); }
  } else if (queries[request.method]) {
    query(request, sequence);
  } else {
    failure(request.id, 'UNKNOWN_METHOD', `unknown method ${request.method}`);
  }
});
lines.on('close', () => { process.exitCode = 0; });
