#!/usr/bin/env node
// 按 docs/reviews/2026-12-05-benchmark.md 第 3 章的规格生成性能树。
// 评审时的原件未保存，此文件按用途重写，不保证逐字一致。
//
// 用法: node scripts/bench/gen.mjs <输出目录> [树名...]
// 不给树名时生成报告第 3 章的四棵：wide100k tree1m dirs200k hl50k。
// 另有四棵按需生成：wide200k 与 wide500k（OQ-07 极端宽目录）、mix100k（5-1 并发实验用）、deep262k（deep1m 的四分之一，5-1 的深树档）。
// 性能树的文件全部是空文件：遍历成本只取决于条目数。

import fs from "node:fs";
import path from "node:path";

const [out, ...wanted] = process.argv.slice(2);
if (!out) {
  console.error("usage: node scripts/bench/gen.mjs <output-dir> [tree...]");
  process.exit(2);
}

const mkdir = (dir) => fs.mkdirSync(dir, { recursive: true });
const touch = (file) => fs.writeFileSync(file, Buffer.alloc(0));
const pad = (n, width) => String(n).padStart(width, "0");

const trees = {
  // 一个目录下 10 万个文件：极端宽目录。
  wide100k(root) {
    mkdir(root);
    for (let i = 0; i < 100000; i++) touch(path.join(root, `f${pad(i, 6)}.txt`));
  },
  // 单层 20 万条目：OQ-07 极端宽目录的中档。
  wide200k(root) {
    mkdir(root);
    for (let i = 0; i < 200000; i++) touch(path.join(root, `f${pad(i, 6)}.txt`));
  },
  // 单层 50 万条目：OQ-07 极端宽目录的上限。
  wide500k(root) {
    mkdir(root);
    for (let i = 0; i < 500000; i++) touch(path.join(root, `f${pad(i, 6)}.txt`));
  },
  // 10 × 10 × 10 的三层树，每个叶目录 1000 个文件：100 万文件。
  tree1m(root) {
    for (let a = 0; a < 10; a++)
      for (let b = 0; b < 10; b++)
        for (let c = 0; c < 10; c++) {
          const leaf = path.join(root, `a${a}`, `b${b}`, `c${c}`);
          mkdir(leaf);
          for (let f = 0; f < 1000; f++) touch(path.join(leaf, `f${pad(f, 4)}.txt`));
        }
  },
  // 1000 个分组，每组 200 个叶目录，每个叶目录 1 个文件：20 万目录。
  dirs200k(root) {
    for (let g = 0; g < 1000; g++) {
      const group = path.join(root, `g${pad(g, 4)}`);
      mkdir(group);
      for (let d = 0; d < 200; d++) {
        const leaf = path.join(group, `d${pad(d, 3)}`);
        mkdir(leaf);
        touch(path.join(leaf, "f.txt"));
      }
    }
  },
  // 5 万个文件各加 1 个硬链接：硬链接去重。
  hl50k(root) {
    mkdir(root);
    const source = path.join(root, "source.txt");
    fs.writeFileSync(source, Buffer.alloc(1024));
    for (let i = 0; i < 50000; i++) fs.linkSync(source, path.join(root, `h${pad(i, 5)}.txt`));
  },
  // 1000 个目录 × 100 个文件：10 万条目，目录与文件比例居中（5-1 并发实验的 10 万档）。
  mix100k(root) {
    for (let d = 0; d < 1000; d++) {
      const dir = path.join(root, `d${pad(d, 4)}`);
      mkdir(dir);
      for (let f = 0; f < 100; f++) touch(path.join(dir, `f${pad(f, 3)}.txt`));
    }
  },
  // 二叉分支到第 17 层，每个叶目录 1 个文件：262143 目录、131072 文件，共 393215 条目。
  deep262k(root) {
    mkdir(root);
    let level = [root];
    for (let depth = 1; depth <= 17; depth++) {
      const next = [];
      for (const parent of level)
        for (const name of ["a", "b"]) {
          const dir = path.join(parent, name);
          fs.mkdirSync(dir);
          next.push(dir);
          if (depth === 17) touch(path.join(dir, "f.txt"));
        }
      level = next;
    }
  },
};

const names = wanted.length > 0 ? wanted : ["wide100k", "tree1m", "dirs200k", "hl50k"];
for (const name of names) {
  const build = trees[name];
  if (!build) {
    console.error(`unknown tree: ${name}. known: ${Object.keys(trees).join(" ")}`);
    process.exit(2);
  }
  const root = path.join(out, name);
  if (fs.existsSync(root)) {
    console.error(`already exists: ${root}`);
    process.exit(2);
  }
  const startedAt = Date.now();
  build(root);
  console.log(`${name} generated under ${out} in ${((Date.now() - startedAt) / 1000).toFixed(1)}s`);
}
