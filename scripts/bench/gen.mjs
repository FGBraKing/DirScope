#!/usr/bin/env node
// 按 docs/reviews/2026-12-05-benchmark.md 第 3 章的规格生成四棵性能树。
// 评审时的原件未保存，此文件按用途重写，不保证逐字一致。

import fs from "node:fs";
import path from "node:path";

const out = process.argv[2];
if (!out) {
  console.error("usage: node scripts/bench/gen.mjs <output-dir>");
  process.exit(2);
}

const mkdir = (dir) => fs.mkdirSync(dir, { recursive: true });
const touch = (file, size = 64) => fs.writeFileSync(file, Buffer.alloc(size));

const wide = path.join(out, "wide100k");
mkdir(wide);
for (let i = 0; i < 100000; i++) {
  touch(path.join(wide, `f${String(i).padStart(6, "0")}.txt`));
}

const tree = path.join(out, "tree1m");
for (let a = 0; a < 10; a++) {
  for (let b = 0; b < 10; b++) {
    for (let c = 0; c < 10; c++) {
      const leaf = path.join(tree, `a${a}`, `b${b}`, `c${c}`);
      mkdir(leaf);
      for (let f = 0; f < 1000; f++) {
        touch(path.join(leaf, `f${String(f).padStart(4, "0")}.txt`));
      }
    }
  }
}

const dirs = path.join(out, "dirs200k");
for (let g = 0; g < 1000; g++) {
  const group = path.join(dirs, `g${String(g).padStart(4, "0")}`);
  mkdir(group);
  for (let d = 0; d < 200; d++) {
    const leaf = path.join(group, `d${String(d).padStart(3, "0")}`);
    mkdir(leaf);
    touch(path.join(leaf, "f.txt"));
  }
}

const hardlinks = path.join(out, "hl50k");
mkdir(hardlinks);
const source = path.join(hardlinks, "source.txt");
touch(source, 1024);
for (let i = 0; i < 50000; i++) {
  fs.linkSync(source, path.join(hardlinks, `h${String(i).padStart(5, "0")}.txt`));
}

console.log(`generated four trees under ${out}`);
