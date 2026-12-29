import type { Terminal } from "@xterm/xterm";

const octet = String.raw`(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)`;
const v4 = "(?:" + octet + "\\.){3}" + octet;
const v6 =
  "(?<![\\w:])(?:[a-fA-F0-9]{0,4}:){2,8}(?:" +
  v4 +
  "|[a-fA-F0-9]{0,4})(?![\\w:]|\\.\\d)";
const dottedTail = new RegExp(v4 + "$");
function validIPv6(text: string) {
  // Count 16-bit groups, including dotted tails. A single :: fills missing groups.
  const parts = text.replace(dottedTail, "0:0").split("::");
  const groups = parts.flatMap((part) => (part ? part.split(":") : []));
  return (
    groups.every(Boolean) &&
    (parts.length === 1
      ? groups.length === 8
      : parts.length === 2 && groups.length < 8)
  );
}
const rules = {
  date: /\b\d{4}-(?:1[0-2]|0?[1-9])-(?:[12]\d|3[01]|0?[1-9])\b|(?<![\w:])(?:2[0-3]|1\d|0?\d):(?:[1-5]\d|0?\d):(?:[1-5]\d|0?\d)(?:\.\d+)?\b(?!:)/,
  alert: /Error|ERROR|offline|Warning/,
  url: /\b(?:https?:\/\/|ftp:\/\/|www\.)[\w./\-~%@()+:?&=#!]*[\w/]/,
  keyword:
    /\b(?:display|brief|version|configuration|device|diagnose|startup|interface|information|succeeded|local|remote|pki|ip|ipv6|address|policy|template)\b|<[^<>]+>|\[[^\[\]]+\]/,
  info: new RegExp("^Info|HRP_M|HRP_S|(?<![\\w.])" + v4 + "(?!\\w|\\.\\d)"),
  ipv6: new RegExp(v6),
};
// Numbered captures avoid allocating and enumerating a groups object per token.
const pattern = new RegExp(
  [rules.date, rules.alert, rules.url, rules.keyword, rules.info, rules.ipv6]
    .map((rule) => "(" + rule.source + ")")
    .join("|"),
  "g",
);
type Kind = "date" | "alert" | "keyword" | "info";
export function matches(text: string) {
  const result: { start: number; end: number; kind: Kind }[] = [];
  for (let m; (m = pattern.exec(text));) {
    const [, date, alert, url, keyword, , ipv6] = m;
    if (ipv6 && !validIPv6(ipv6)) continue;
    const kind = date
      ? "date"
      : alert
        ? "alert"
        : url || keyword
          ? "keyword"
          : "info";
    result.push({ start: m.index, end: pattern.lastIndex, kind });
  }
  return result;
}

export function previewParts(line: string) {
  const parts: { text: string; kind: Kind | "foreground" }[] = [];
  let cursor = 0;
  for (const m of matches(line)) {
    if (cursor < m.start)
      parts.push({ text: line.slice(cursor, m.start), kind: "foreground" });
    parts.push({ text: line.slice(m.start, m.end), kind: m.kind });
    cursor = m.end;
  }
  if (cursor < line.length)
    parts.push({ text: line.slice(cursor), kind: "foreground" });
  return parts;
}

// Only paint the visible DOM. Keep PTY bytes, ANSI state, selection and copy intact.
export function highlightTerminal(term: Terminal) {
  const container = term.element?.querySelector<HTMLElement>(".xterm-rows");
  if (
    !container ||
    !globalThis.CSS?.highlights ||
    typeof Highlight === "undefined"
  )
    return;
  const layers = {} as Record<Kind, Highlight>;
  for (const key of ["date", "alert", "keyword", "info"] as const) {
    const name = "shell-" + key;
    const layer = CSS.highlights.get(name) ?? new Highlight();
    CSS.highlights.set(name, layer);
    layers[key] = layer;
  }
  const marked = new Map<Element, [Highlight, StaticRange][]>();
  function clear(row: Element) {
    for (const [layer, range] of marked.get(row) ?? []) layer.delete(range);
    marked.delete(row);
  }
  const rows = container.children;
  function paint(first: number, last: number) {
    let text = "";
    for (let r = first; r < last; r++) {
      clear(rows[r]);
      text += rows[r].textContent;
    }
    // Most lines contain no tokens. Only walk style spans on a match.
    const tokens = matches(text);
    let i = 0,
      offset = 0;
    for (let r = first; r < last && i < tokens.length; r++) {
      const row = rows[r];
      for (
        let span = row.firstElementChild;
        span && i < tokens.length;
        span = span.nextElementSibling
      ) {
        const node = span.firstChild;
        if (!(node instanceof Text)) continue;
        const start = offset;
        offset += node.length;
        if (tokens[i].start >= offset) continue;
        const paintable =
          !span.className.includes("xterm-cursor") &&
          !span.className.includes("xterm-fg-") &&
          !(span as HTMLElement).style.color;
        while (i < tokens.length && tokens[i].start < offset) {
          const token = tokens[i];
          if (paintable) {
            const range = new StaticRange({
              startContainer: node,
              endContainer: node,
              startOffset: Math.max(token.start - start, 0),
              endOffset: Math.min(token.end, offset) - start,
            });
            const layer = layers[token.kind];
            layer.add(range);
            if (!marked.has(row)) marked.set(row, []);
            marked.get(row)!.push([layer, range]);
          }
          if (token.end > offset) break;
          i++;
        }
      }
    }
  }
  const wrapped = new WeakSet<Element>();
  function refresh(changed?: Set<Node>) {
    const buffer = term.buffer.active;
    const top = buffer.viewportY;
    let first = 0,
      dirty = false;
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      const wraps = i > 0 && !!buffer.getLine(top + i)?.isWrapped;
      const boundaryChanged = wrapped.has(row) !== wraps;
      if (boundaryChanged) {
        if (wraps) wrapped.add(row);
        else wrapped.delete(row);
      }
      // When a soft wrap breaks, both halves need their own tokens again.
      if (i && !wraps) {
        if (dirty || boundaryChanged) paint(first, i);
        first = i;
        dirty = false;
      }
      dirty ||= boundaryChanged || !changed || changed.has(row);
    }
    if (dirty) paint(first, rows.length);
  }
  const observer = new MutationObserver((records) => {
    const changed = new Set<Node>();
    for (const record of records) {
      if (record.target === container) {
        for (const row of record.removedNodes)
          if (row instanceof Element) clear(row);
        if (record.previousSibling) changed.add(record.previousSibling);
        for (const row of record.addedNodes) changed.add(row);
      } else {
        // A repaint may replace a row, a span or just the text it contains.
        let row: Node | null = record.target;
        while (row && row.parentNode !== container) row = row.parentNode;
        if (row) changed.add(row);
      }
    }
    refresh(changed);
  });
  observer.observe(container, {
    childList: true,
    characterData: true,
    subtree: true,
  });
  refresh();
  return () => {
    observer.disconnect();
    for (const row of marked.keys()) clear(row);
  };
}
