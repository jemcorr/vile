// Writes fixtures/hit_<name>.json from fixtures/keys_<name>.json with app/src/lib/interactions.ts.
// Run from this directory: node --experimental-strip-types gen_hit_fixture.ts corne corne-owner
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { hitKey, rotate } from "../../../app/src/lib/interactions.ts";
import type { BoardKeyDto } from "../../../app/src/lib/types.ts";

const here = dirname(fileURLToPath(import.meta.url));

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

for (const name of process.argv.slice(2)) {
  const keys: BoardKeyDto[] = JSON.parse(readFileSync(join(here, "fixtures", `keys_${name}.json`), "utf8"));
  let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const k of keys) {
    for (const [dx, dy] of [[0, 0], [k.w, 0], [k.w, k.h], [0, k.h]]) {
      const p = rotate(k, { x: k.x + dx, y: k.y + dy });
      minX = Math.min(minX, p.x); minY = Math.min(minY, p.y);
      maxX = Math.max(maxX, p.x); maxY = Math.max(maxY, p.y);
    }
  }
  minX -= 1; minY -= 1; maxX += 1; maxY += 1;
  const rand = mulberry32(1);
  const cases = [];
  for (let i = 0; i < 1000; i++) {
    const x = minX + rand() * (maxX - minX);
    const y = minY + rand() * (maxY - minY);
    cases.push({ x, y, hit: hitKey(keys, { x, y }) });
  }
  writeFileSync(join(here, "fixtures", `hit_${name}.json`), JSON.stringify({ keys, cases }) + "\n");
  console.log(name, cases.filter((c) => c.hit !== null).length, "hits /", cases.length);
}
