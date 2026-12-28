import readline from 'node:readline';

let lastUpdate = null;
const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on('line', (line) => {
  const request = JSON.parse(line);
  const reply = (result) => process.stdout.write(JSON.stringify({ id: request.id, ok: true, result }) + '\n');
  const fail = (id, code) => process.stdout.write(JSON.stringify({ id, ok: false, error: { code, message: code } }) + '\n');
  if (request.method === 'echo') reply(request.params);
  else if (request.method === 'pid') reply({ pid: process.pid });
  else if (request.method === 'update' && request.params.file === 'scripts/refused.ts') fail(request.id, 'INVALID_FILE');
  else if (request.method === 'update') { lastUpdate = request.params; reply({ updated: true }); }
  else if (request.method === 'lastUpdate') reply(lastUpdate);
  else if (request.method === 'slow') setTimeout(() => reply({ slow: true }), 250);
  else if (request.method === 'nullError') fail(null, 'NULL_ID');
  else if (request.method === 'crash') process.exit(17);
  else fail(request.id, 'UNKNOWN');
});
