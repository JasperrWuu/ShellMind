export type Axis = "x" | "y";
export type Edge = "left" | "right" | "top" | "bottom";
export type Branch = { axis: Axis; children: Tree[]; weights: number[] };
export type Tree = number | Branch;
export type Box = { x: number; y: number; w: number; h: number };
export type Divider = {
  parent: Branch;
  index: number;
  box: Box;
  position: number;
};
export const full: Box = { x: 0, y: 0, w: 100, h: 100 };
export function group(axis: Axis, children: Tree[]): Tree {
  if (children.length === 1) return children[0];
  return { axis, children, weights: children.map(() => 1 / children.length) };
}
export function tile(ids: number[]): Tree | undefined {
  if (ids.length < 3) return ids.length ? group("x", ids) : undefined;
  const n = Math.ceil(ids.length / 2);
  return group("y", [group("x", ids.slice(0, n)), group("x", ids.slice(n))]);
}
export function remove(tree: Tree, id: number): Tree | undefined {
  if (typeof tree === "number") return tree === id ? undefined : tree;
  const children: Tree[] = [],
    weights: number[] = [];
  tree.children.forEach((part, i) => {
    const kept = remove(part, id);
    if (kept !== undefined) {
      children.push(kept);
      weights.push(tree.weights[i]);
    }
  });
  if (children.length <= 1) return children[0];
  const total = weights.reduce((a, b) => a + b, 0);
  return { axis: tree.axis, children, weights: weights.map((v) => v / total) };
}
export function dock(tree: Tree, id: number, target: number, edge: Edge): Tree {
  const base = remove(tree, id);
  if (base === undefined || target === id) return tree;
  let found = false;
  function insert(t: Tree): Tree {
    if (typeof t !== "number")
      return { ...t, children: t.children.map(insert) };
    if (t !== target) return t;
    found = true;
    return group(
      edge === "left" || edge === "right" ? "x" : "y",
      edge === "left" || edge === "top" ? [id, t] : [t, id],
    );
  }
  const next = insert(base);
  return found ? next : tree;
}
export function measure(t?: Tree) {
  const panes = new Map<number, Box>(),
    bars: Divider[] = [];
  function visit(node: Tree, b: Box) {
    if (typeof node === "number") {
      panes.set(node, b);
      return;
    }
    const { axis, children, weights } = node,
      size = axis === "x" ? "w" : "h";
    let start = b[axis];
    children.forEach((c, index) => {
      const len = b[size] * weights[index];
      visit(c, { ...b, [axis]: start, [size]: len });
      start += len;
      if (index < children.length - 1)
        bars.push({ parent: node, index, box: b, position: start });
    });
  }
  if (t !== undefined) visit(t, full);
  return { panes, bars };
}
export function boxStyle(b: Box) {
  return {
    left: b.x + "%",
    top: b.y + "%",
    width: b.w + "%",
    height: b.h + "%",
  };
}
export function edgeAt(x: number, y: number): Edge | undefined {
  if (x < 0 || x > 1 || y < 0 || y > 1) return;
  const distances = { left: x, right: 1 - x, top: y, bottom: 1 - y };
  const edge = (Object.keys(distances) as Edge[]).sort(
    (a, b) => distances[a] - distances[b],
  )[0];
  if (distances[edge] < 0.36) return edge;
}
export function minimum(tree: Tree, axis: Axis): number {
  if (typeof tree === "number") return axis === "x" ? 160 : 108;
  const sizes = tree.children.map((c) => minimum(c, axis));
  return tree.axis === axis
    ? sizes.reduce((a, b) => a + b, 0)
    : Math.max(...sizes);
}
export function resizePair(
  { parent, index }: Divider,
  delta: number,
  length: number,
  initial: number,
) {
  const w = parent.weights,
    sum = w[index] + w[index + 1];
  const low = minimum(parent.children[index], parent.axis) / length;
  const high = sum - minimum(parent.children[index + 1], parent.axis) / length;
  if (low > high) return;
  w[index] = Math.max(low, Math.min(high, initial + delta / length));
  w[index + 1] = sum - w[index];
}
