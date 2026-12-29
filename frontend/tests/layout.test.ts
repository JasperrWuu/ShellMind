import { it, expect } from "vitest";
import {
  dock,
  edgeAt,
  measure,
  minimum,
  remove,
  resizePair,
  tile,
  type Tree,
  type Edge,
} from "../src/layout";

it("tiles every tab in order with independent, even rows and no four-pane limit", () => {
  for (let count = 1; count <= 25; count++) {
    const ids = Array.from({ length: count }, (_, i) => i + 1);
    const { panes, bars } = measure(tile(ids));
    expect([...panes.keys()]).toEqual(ids);
    expect(bars.length).toBe(count - 1);
    const top = count < 3 ? count : Math.ceil(count / 2);
    for (const [id, b] of panes) {
      expect(b.w).toBeCloseTo(100 / (id <= top ? top : count - top));
      expect(b.h).toBe(count < 3 ? 100 : 50);
      expect(b.y).toBe(id <= top ? 0 : 50);
    }
  }
});
it("uses the nearest edge, cancels center drops and can move an existing pane", () => {
  expect(edgeAt(0.5, 0.5)).toBeUndefined();
  expect(edgeAt(-0.1, 0)).toBeUndefined();
  const cases: [number, number, Edge][] = [
    [0.01, 0.5, "left"],
    [0.9, 0.2, "right"],
    [0.5, 0.1, "top"],
    [0.4, 0.9, "bottom"],
  ];
  for (const [x, y, edge] of cases) {
    expect(edgeAt(x, y)).toBe(edge);
    const tree = dock(tile([1, 2, 3])!, 1, 3, edge);
    const { panes } = measure(tree);
    expect(panes.size).toBe(3);
    const a = panes.get(1)!,
      b = panes.get(3)!;
    expect(edgeAt((a.x - b.x) / 100 + 0.5, (a.y - b.y) / 100 + 0.5)).toBe(edge);
    expect([...measure(remove(tree, 1)).panes.keys()]).toEqual([2, 3]);
  }
});
it("merges vacated space and clamps a divider against nested minimum sizes", () => {
  let tree: Tree = dock(1, 2, 1, "right");
  tree = dock(tree, 3, 2, "bottom");
  tree = dock(tree, 4, 1, "left");
  expect(minimum(tree, "x")).toBe(480);
  expect(minimum(tree, "y")).toBe(216);
  const d = measure(tree).bars.find((d) => d.parent === tree)!;
  resizePair(d, -600, 800, 0.5);
  expect(measure(tree).panes.get(4)?.w).toBeCloseTo(20);
  expect(measure(tree).panes.get(2)?.w).toBeCloseTo(60);
  expect(dock(tree, 4, 999, "right")).toBe(tree);
  expect(measure(remove(tree, 3)).panes.get(2)?.h).toBe(100);
});
