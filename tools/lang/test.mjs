import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import readline from 'node:readline';
import test from 'node:test';

const here = dirname(fileURLToPath(import.meta.url));
const sandbox = resolve(here, '../../..');
const compiler = process.env.GTSTUDIO_TEST_GTTS || resolve(sandbox, 'GT-PC/tools/gtts');
const unix = { skip: process.platform === 'win32' };

async function within(promise, milliseconds) {
  let timer;
  try {
    return await Promise.race([promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(`timed out after ${milliseconds} ms`)), milliseconds);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

class Client {
  constructor(project) {
    this.next = 1;
    this.pending = new Map();
    this.child = spawn(process.execPath, [resolve(here, 'server.mjs'), '--project', project,
      '--compiler', compiler, '--declarations', here], { stdio: ['pipe', 'pipe', 'inherit'] });
    this.lines = readline.createInterface({ input: this.child.stdout, crlfDelay: Infinity });
    this.lines.on('line', (line) => {
      const response = JSON.parse(line);
      const pending = this.pending.get(response.id);
      if (pending) { this.pending.delete(response.id); pending.resolve(response); }
    });
  }
  sendBatch(requests) {
    const sent = requests.map(({ method, params = {} }) => {
      const id = this.next++;
      const promise = new Promise((resolvePromise) => this.pending.set(id, { resolve: resolvePromise }));
      return { id, method, params, promise };
    });
    this.child.stdin.write(sent.map(({ id, method, params }) => JSON.stringify({ id, method, params }) + '\n').join(''));
    return sent;
  }
  send(method, params = {}) { return this.sendBatch([{ method, params }])[0]; }
  async rawRequest(method, params = {}, milliseconds = 3000) {
    return within(this.send(method, params).promise, milliseconds);
  }
  async request(method, params = {}) {
    const response = await this.rawRequest(method, params);
    assert.equal(response.ok, true, JSON.stringify(response));
    return response.result;
  }
  close() { this.child.kill(); }
}

function fixture() {
  const project = mkdtempSync(resolve(tmpdir(), 'studio-lang-node-'));
  mkdirSync(resolve(project, 'scripts'));
  const main = resolve(project, 'scripts/main.ts');
  writeFileSync(main, 'import { notify } from "gtts:ui";\nnotify("hello");\n');
  return { project, main };
}

test('a newer query cancels an older query that has not answered', async () => {
  const { project, main } = fixture();
  const client = new Client(project);
  try {
    await client.request('update', { file: 'scripts/main.ts', text: 'import { notify } from "gtts:ui";\nnotify("hello");\n' });
    const [older, newer] = client.sendBatch([
      { method: 'diagnostics', params: { file: 'scripts/main.ts' } },
      { method: 'completion', params: { file: 'scripts/main.ts', line: 2, column: 7 } },
    ]);
    const first = await older.promise;
    const second = await newer.promise;
    assert.equal(first.ok, false);
    assert.equal(first.error.code, 'CANCELLED');
    assert.equal(second.ok, true);
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('rename uses UTF-8 byte offsets and rejects paths outside the project', async () => {
  const { project } = fixture();
  const client = new Client(project);
  try {
    const file = 'scripts/main.ts';
    await client.request('update', { file, text: 'const café = 1;\ncafé;\n' });
    const result = await client.request('rename', { file, offset: 18, new_name: 'thé' });
    const edits = result.edits.map(({ file, start, end, text }) => ({ file, start, end, text }))
      .sort((left, right) => left.start - right.start);
    assert.deepEqual(edits, [
      { file, start: 6, end: 11, text: 'thé' },
      { file, start: 17, end: 22, text: 'thé' },
    ]);
    const invalid = await client.send('update', { file: '../outside.ts', text: '' }).promise;
    assert.equal(invalid.ok, false);
    assert.equal(invalid.error.code, 'INVALID_FILE');
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('project diagnostics use the public problem shape', async () => {
  const project = mkdtempSync(resolve(tmpdir(), 'studio-lang-problem-'));
  mkdirSync(resolve(project, 'scripts'));
  writeFileSync(resolve(project, 'mod.toml'), 'permissions = [\n');
  const client = new Client(project);
  try {
    const result = await client.request('diagnostics', {});
    assert.equal(result.diagnostics.length, 1);
    assert.equal(result.diagnostics[0].column, 1);
    assert.equal(result.diagnostics[0].severity, 'error');
    assert.equal('col' in result.diagnostics[0], false);
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('a scripts folder symlink is not followed', unix, async () => {
  const { project } = fixture();
  const outside = mkdtempSync(resolve(tmpdir(), 'studio-lang-outside-'));
  writeFileSync(resolve(outside, 'secret.ts'), 'export const SECRET_KEY = "hidden";\n');
  rmSync(resolve(project, 'scripts'), { recursive: true });
  symlinkSync(outside, resolve(project, 'scripts'), 'dir');
  const client = new Client(project);
  try {
    const response = await client.rawRequest('hover', { file: 'scripts/secret.ts', offset: 17 });
    assert.equal(response.ok, false);
    assert.equal(response.error.code, 'INVALID_FILE');
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});

test('a single-file FIFO is refused without blocking', unix, async () => {
  const { project } = fixture();
  execFileSync('mkfifo', [resolve(project, 'scripts/pipe.ts')]);
  const client = new Client(project);
  try {
    const response = await client.rawRequest('update', { file: 'scripts/pipe.ts', text: 'const value = 1;\n' }, 500);
    assert.equal(response.ok, false);
    assert.equal(response.error.code, 'INVALID_FILE');
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('a mod.toml symlink is not read', unix, async () => {
  const { project } = fixture();
  const outside = mkdtempSync(resolve(tmpdir(), 'studio-lang-mod-'));
  const target = resolve(outside, 'mod.toml');
  writeFileSync(target, 'OUTSIDE_SECRET = [\n');
  symlinkSync(target, resolve(project, 'mod.toml'));
  const client = new Client(project);
  try {
    const result = await client.request('diagnostics', { file: 'scripts/main.ts' });
    assert.equal(JSON.stringify(result).includes('OUTSIDE_SECRET'), false);
    assert.equal(result.diagnostics.some((item) => item.code === 'MOD_TOML'), true);
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});

test('a mod.toml FIFO does not block startup', unix, async () => {
  const { project } = fixture();
  execFileSync('mkfifo', [resolve(project, 'mod.toml')]);
  const client = new Client(project);
  try {
    const response = await client.rawRequest('diagnostics', { file: 'scripts/main.ts' }, 500);
    assert.equal(response.ok, true);
    assert.equal(response.result.diagnostics.some((item) => item.code === 'MOD_TOML'), true);
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('4 MiB of escaped text fits on the wire', async () => {
  const { project } = fixture();
  const client = new Client(project);
  try {
    const response = await client.rawRequest('update', {
      file: 'scripts/main.ts', text: '\u0001'.repeat(4 * 1024 * 1024),
    }, 3000);
    assert.equal(response.ok, true, JSON.stringify(response));
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});

test('an oversized request answers with its own id', async () => {
  const { project } = fixture();
  const client = new Client(project);
  try {
    const sent = client.send('update', { file: 'scripts/main.ts', text: 'x'.repeat(26 * 1024 * 1024) });
    const response = await within(sent.promise, 3000);
    assert.equal(response.id, sent.id);
    assert.equal(response.ok, false);
    assert.equal(response.error.code, 'REQUEST_TOO_LARGE');
  } finally {
    client.close();
    rmSync(project, { recursive: true, force: true });
  }
});
