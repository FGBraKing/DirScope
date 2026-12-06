#!/usr/bin/env node
// 文档校验：表格列数、编号引用、章节引用、相对链接、正式文档不得引用计划。
// 用法：node scripts/check-docs.mjs [docs 目录]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const docsDir = path.resolve(process.argv[2] ?? path.join(root, 'docs'));

function walk(dir, out = []) {
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory()) walk(p, out);
    else if (ent.name.endsWith('.md')) out.push(p);
  }
  return out;
}

const files = walk(docsDir).sort();
const rel = (p) => path.relative(docsDir, p).split(path.sep).join('/');
const text = new Map(files.map((f) => [rel(f), fs.readFileSync(f, 'utf8')]));
const errors = [];
const fail = (file, line, msg) => errors.push(`${file}:${line}: ${msg}`);

// 去掉代码围栏里的内容之后的行，保留行号。
function linesOf(content) {
  const out = [];
  let fence = false;
  content.split('\n').forEach((line, i) => {
    if (line.startsWith('```')) { fence = !fence; return; }
    if (!fence) out.push([i + 1, line]);
  });
  return out;
}
function proseLines(file) {
  return linesOf(text.get(file));
}

const ID_RE = /\b(?:FR-[A-Z]|NFR-[A-Z]|AR|OQ|G|A|D|T|V|R)-\d\d\b/g;
const ID_DEF = /^\| ((?:FR-[A-Z]|NFR-[A-Z]|AR|OQ|G|A|D|T|V|R)-\d\d) \|/;
const headings = new Map();

for (const file of text.keys()) {
  // 1) 表格列数
  let cols = null;
  for (const [n, line] of proseLines(file)) {
    if (line.startsWith('|')) {
      const c = line.replace(/^\|/, '').replace(/\|\s*$/, '').split(/(?<!\\)\|/).length;
      if (cols === null) cols = c;
      else if (c !== cols) fail(file, n, `表格列数 ${c}，表头是 ${cols}`);
    } else cols = null;
  }
  // 章节编号
  const set = new Set();
  for (const [, line] of proseLines(file)) {
    const m = line.match(/^#{2,4} (\d+(?:\.\d+)*)\.?\s/);
    if (m) set.add(m[1]);
  }
  headings.set(file, set);
}

// 2) 编号：定义与引用
const defined = new Map();
for (const file of text.keys()) {
  for (const [n, line] of proseLines(file)) {
    const m = line.match(ID_DEF);
    if (!m) continue;
    // 同一文件内允许重复出现（例如 oq.md 的汇总表与详情表），跨文件重复才是问题。
    if (defined.has(m[1]) && !defined.get(m[1]).startsWith(file + ":"))
      fail(file, n, `编号 ${m[1]} 已经在 ${defined.get(m[1])} 定义`);
    else defined.set(m[1], `${file}:${n}`);
  }
}
for (const file of text.keys()) {
  for (const [n, line] of proseLines(file)) {
    for (const m of line.matchAll(ID_RE)) if (!defined.has(m[0])) fail(file, n, `编号 ${m[0]} 没有定义`);
  }
}

// 3) 章节引用：文件名.md §N(.M)
for (const file of text.keys()) {
  for (const [n, line] of proseLines(file)) {
    for (const m of line.matchAll(/\b([A-Za-z]+)\.md §(\d+(?:\.\d+)?)/g)) {
      const target = `${m[1]}.md`;
      if (target === 'task.md') continue; // task.md 不在 docs 目录里
      if (!headings.has(target)) fail(file, n, `引用了不存在的文档 ${target}`);
      else if (!headings.get(target).has(m[2])) fail(file, n, `${target} 里没有章节 §${m[2]}`);
    }
  }
}

// 4) 相对链接
for (const file of text.keys()) {
  for (const [n, line] of proseLines(file)) {
    for (const m of line.matchAll(/\]\((\.{1,2}\/[^)\s]*)\)/g)) {
      const target = path.normalize(path.join(path.dirname(path.join(docsDir, file)), m[1].split('#')[0]));
      if (!fs.existsSync(target)) fail(file, n, `链接目标不存在：${m[1]}`);
    }
  }
}

// 5) 正式文档不得链接到 plans/ 内的文件
const isPlan = (file) => file === 'plans' || file.startsWith('plans/');
for (const file of text.keys()) {
  if (isPlan(file)) continue;
  for (const [n, line] of proseLines(file)) {
    for (const m of line.matchAll(/\]\((\.{1,2}\/[^)\s]*)\)/g)) {
      const target = path.normalize(path.join(path.dirname(path.join(docsDir, file)), m[1].split('#')[0]));
      const relTarget = path.relative(docsDir, target).split(path.sep).join('/');
      if (relTarget === 'plans' || relTarget.startsWith('plans/'))
        fail(file, n, `正式文档不得链接到计划文件：${m[1]}`);
    }
  }
}

// 6) 正式文档与仓库根 README.md 不得出现 docs/plans 字样。
// docs/README.md 里描述 plans/ 目录约定的文字不带路径前缀，不受此限制。
for (const file of text.keys()) {
  if (isPlan(file)) continue;
  for (const [n, line] of proseLines(file)) {
    if (line.includes('docs/plans')) fail(file, n, '正式文档不得出现 docs/plans 字样');
  }
}
const rootReadmePath = path.join(root, 'README.md');
if (fs.existsSync(rootReadmePath)) {
  for (const [n, line] of linesOf(fs.readFileSync(rootReadmePath, 'utf8'))) {
    if (line.includes('docs/plans')) fail('README.md', n, '正式文档不得出现 docs/plans 字样');
  }
}

const summary = `${files.length} 个文档，${defined.size} 个已定义的编号`;
if (errors.length) {
  for (const e of errors) console.error(`ERROR ${e}`);
  console.error(`文档校验失败：${errors.length} 个问题（${summary}）`);
  process.exit(1);
}
console.log(`文档校验通过（${summary}）`);
