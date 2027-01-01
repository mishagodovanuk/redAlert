import { expect, test } from "vitest";
import { frame, onScreen, show, Taken } from "./picture";

test("a picture holds the whole graph, sharp if it is small and never too large to open", () => {
  const one = frame([{ x: 50, y: 50 }]);
  expect(one.scale).toBe(2);
  expect(one.x + one.w / 2).toBe(50);
  for (const far of [1, 500, 5000, 100_000, 2_000_000]) {
    for (const nodes of [[{ x: -far, y: 0 }, { x: far, y: 10 }], [{ x: 0, y: -far }, { x: 3, y: far }], [{ x: -far, y: -far }, { x: far, y: far }]]) {
      const f = frame(nodes);
      for (const n of nodes) {
        expect(n.x > f.x && n.x < f.x + f.w && n.y > f.y && n.y < f.y + f.h).toBe(true);
      }
      expect(Math.max(f.w, f.h) * f.scale).toBeLessThanOrEqual(8000.001);
      expect(f.w * f.h * f.scale ** 2).toBeLessThanOrEqual(40e6 + 1);
    }
  }
});

test("the name of a link moves out of the way, and is left out where it would be cut", () => {
  const taken = new Taken();
  const [a, b] = [{ x: -200, y: 0 }, { x: 200, y: 0 }];
  expect(taken.on(a, b, 60, 13)).toEqual({ x: 0, y: 0 });
  const second = taken.on(a, b, 60, 13);
  expect(Math.abs(second?.x ?? 0)).toBeGreaterThanOrEqual(60);
  // Labels wider than a grid cell are found from all cells.
  const full = new Taken();
  full.add(0, 0, 900, 20);
  expect(full.on(a, b, 60, 13)).toBeNull();
  expect(full.free(0, 17, 60, 13)).toBe(true);
});

test("without a drawn graph there is no picture", () => {
  expect(onScreen()).toBeNull();
  show({ nodes: [], lines: [] });
  expect(onScreen()).toBeNull();
  show(null);
});
