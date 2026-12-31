import type { IBuffer, IBufferCell, IBufferLine } from "@xterm/xterm";

const MAX_CHARS = 12_000;
const MAX_LINES = 120;

// translateToString includes concealed (SGR 8) text. Read visible cells only,
// ignoring the second half of wide glyphs and stale columns after a resize.
function visibleRow(row: IBufferLine, cols: number, scratch: IBufferCell) {
  let result = "",
    end = 0;
  for (let col = 0; col < Math.min(row.length, cols); col++) {
    const cell = row.getCell(col, scratch);
    if (!cell?.getWidth()) continue;
    const chars = cell.isInvisible() ? "•" : cell.getChars();
    result += chars || " ";
    // Keep explicit spaces before a soft wrap, but discard empty padding.
    if (chars) end = result.length;
    if (end > MAX_CHARS) break;
  }
  return result.slice(0, end);
}

// A best-effort filter for common echoed credentials, applied before clipping.
// The caller still presents the captured text for review before transmission.
const credential =
  /((?:(?:\b|_)(?:password|passwd|passphrase|secret|authorization|(?:access|refresh)?token|api[_-]?key)\b|密码|口令|密钥)["']?(?:\s*[:=：]\s*|\s+))\S.*/i;

export function recentSnapshot(
  buffer: IBuffer,
  cols: number,
  maxChars = MAX_CHARS,
) {
  const limit = Math.min(MAX_CHARS, Math.floor(maxChars));
  if (!(limit > 0)) return { text: "", truncated: buffer.length > 0 };
  const scratch = buffer.getNullCell();
  const lines: string[] = [];
  let length = 0,
    wrapped = "",
    y = buffer.length;
  // Work backwards from the live output, regardless of focus or scroll position.
  // Cap physical work even if a program paints thousands of empty wrapped rows.
  while (
    y > 0 &&
    buffer.length - y < 1024 &&
    lines.length < MAX_LINES &&
    length < limit
  ) {
    const row = buffer.getLine(y - 1);
    if (!row) break;
    wrapped = visibleRow(row, cols, scratch) + wrapped;
    if (wrapped.length > MAX_CHARS || (y === 1 && row.isWrapped)) break;
    y--;
    if (row.isWrapped) continue;
    const line = wrapped.trimEnd().replace(credential, "$1[已隐藏]");
    wrapped = "";
    if (!line && !lines.length) continue;
    length += line.length + (lines.length ? 1 : 0);
    lines.push(line);
  }
  const text = lines.reverse().join("\n");
  // Do not return a dangling low surrogate when clipping a Unicode character.
  let start = Math.max(0, text.length - limit);
  if (start && /[\uDC00-\uDFFF]/.test(text[start])) start++;
  return { text: text.slice(start), truncated: y > 0 || start > 0 };
}
