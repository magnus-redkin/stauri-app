// sync-docs.mjs — copies the documents shown in the app into static/docs/ and
// generates one tiny page per document.
//
// Node rather than shell on purpose: `pnpm build` is the Tauri `beforeBuildCommand`,
// and on Windows Tauri runs that through `cmd`, where `bash` is not necessarily on
// PATH. The same script therefore has to work under bash and cmd alike.
//
// Each page loads viewer.js with `data-doc` set: the viewer reads the name from its
// own script tag rather than the address, because `WebviewUrl::App` takes a path and a
// query string in it is not reliable.
//
// The file list mirrors DOC_WHITELIST in src-tauri/src/dapp.rs: a document added there
// must be added here too.
//
// Only files whose content changed are written. `vite dev` runs this script on every
// start, and rewriting eight identical copies (plus their pages) on each start printed
// a list that looked like work and, worse, touched timestamps in the watched tree for
// no reason.

import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, basename } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

const FILES = [
  'ru/web3im.md',
  'ru/architecture.md',
  'ru/auth_and_sync.md',
  'ru/comparison.md',
  'en/web3im.md',
  'en/architecture.md',
  'en/auth_and_sync.md',
  'en/comparison.md',
];

/** Whether two paths already hold the same bytes. A missing file counts as different. */
function sameBytes(a, b) {
  try {
    return readFileSync(a).equals(readFileSync(b));
  } catch {
    return false;
  }
}

/** Copies a file only when its content differs; returns whether anything was written. */
function copyIfChanged(src, dest) {
  if (sameBytes(src, dest)) return false;
  mkdirSync(dirname(dest), { recursive: true });
  copyFileSync(src, dest);
  return true;
}

/** Writes text only when the target does not already hold it. */
function writeIfChanged(dest, text) {
  try {
    if (readFileSync(dest, 'utf8') === text) return false;
  } catch {
    // Missing file: fall through and write it.
  }
  mkdirSync(dirname(dest), { recursive: true });
  writeFileSync(dest, text);
  return true;
}

let changed = 0;

for (const file of FILES) {
  const src = join(ROOT, 'docs', file);
  const targetDir = join(ROOT, 'static', 'docs', dirname(file));
  const stem = basename(file, '.md');
  const html = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Stauri — ${basename(file)}</title>
  <link rel="stylesheet" href="/docs/viewer.css" />
</head>
<body>
  <main id="doc"><p>Loading…</p></main>
  <script src="/docs/viewer.js" data-doc="${file}"></script>
</body>
</html>
`;

  const copied = copyIfChanged(src, join(ROOT, 'static', 'docs', file));
  const pageWritten = writeIfChanged(join(targetDir, `${stem}.html`), html);
  if (copied || pageWritten) {
    changed++;
    console.log(`  ${file.replace(/\.md$/, '.html')}`);
  }
}

// Images the documents reference by a `/docs/…` path. They live next to the
// sources in `docs/` and are copied wholesale: a document that names a missing
// file then shows its alt text, and this loop stays one line long.
for (const image of ['stauri_qr.png']) {
  if (copyIfChanged(join(ROOT, 'docs', image), join(ROOT, 'static', 'docs', image))) {
    changed++;
    console.log(`  ${image}`);
  }
}

console.log(
  changed === 0
    ? 'docs already up to date'
    : `synced ${changed} changed file${changed === 1 ? '' : 's'} into static/docs/`
);
