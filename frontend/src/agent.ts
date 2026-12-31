import { address } from "./connections";
import type { Session } from "./terminal";
import type { DeploymentResult } from "./agentDeploy";

export type AgentConfig = {
  endpoint: string;
  models: string[];
  hasKey: boolean;
};
export function localReceiver(address: string) {
  try {
    const host = new URL(address).hostname;
    return (
      host === "localhost" ||
      host === "[::1]" ||
      /^127\.\d+\.\d+\.\d+$/.test(host)
    );
  } catch {
    return false;
  }
}
export const insecureReceiver = (url: string) =>
  /^http:\/\//i.test(url) && !localReceiver(url);
export type Quote = {
  label: string;
  text: string;
  session: number;
  attempt: number;
  output: number;
  protocol: string;
  truncated: boolean;
  captured: number;
  selection: boolean;
};
export type Turn = {
  question: string;
  answer: string;
  quotes: Quote[];
  drafts: Record<number, string>;
  results?: DeploymentResult[];
};
export type Conversation = {
  turns: Turn[];
  draft: string;
  model: string;
  quotes: Quote[];
  id: number;
};
export function describe(t: Session) {
  const endpoint = address(t.profile.config);
  return t.label + (t.label === endpoint ? "" : " · " + endpoint);
}
export function available(t: Session) {
  return (
    t.profile.config.kind !== "RDP" &&
    t.state.status === "已连接" &&
    !t.state.challenge
  );
}
export function matchSource(tabs: Session[], q: Quote) {
  return tabs.find(
    (t) => t.id === q.session && t.attempt() === q.attempt && available(t),
  );
}
export function capture(t: Session, selection?: string): Quote {
  const { text, truncated } =
    selection === undefined
      ? t.snapshot()
      : { text: selection, truncated: false };
  return {
    session: t.id,
    attempt: t.attempt(),
    output: t.outputVersion(),
    protocol: t.profile.config.kind,
    label: describe(t),
    text,
    truncated,
    captured: Date.now(),
    selection: selection !== undefined,
  };
}
export function contextPayload(quotes: Quote[]) {
  return quotes.map(({ text, protocol, truncated }, index) => ({
    id: "S" + (index + 1),
    text,
    protocol,
    truncated,
  }));
}
export function recentTurns(turns: Turn[], quotes: Quote[] = []) {
  let remaining = 256 * 1024;
  const encoder = new TextEncoder();
  let start = turns.length;
  while (start > 0 && turns.length - start < 12) {
    const { question, answer, quotes: prior } = turns[start - 1];
    // S1 ... S8 have meaning only within a fixed ordered set of attempts.
    if (
      quotes.length &&
      (prior.length !== quotes.length ||
        prior.some(
          (q, i) =>
            q.session !== quotes[i].session || q.attempt !== quotes[i].attempt,
        ))
    )
      break;
    remaining -= encoder.encode(question + answer).length;
    if (remaining < 0) break;
    start--;
  }
  return turns
    .slice(start)
    .map(({ question, answer }) => ({ question, answer }));
}
export function resultLabel(turn: Turn, r: DeploymentResult) {
  const index = turn.quotes.findIndex(
    (q) => q.session === r.id && q.attempt === r.attempt,
  );
  return index < 0 ? r.label : `S${index + 1} · ${turn.quotes[index].label}`;
}

// Only complete, explicitly addressed fences can be proposed for review.
// Unrecognized, duplicate or out-of-range targets stay copy-only.
type Block = { code: boolean; text: string; target?: number };
export function parts(answer: string) {
  const blocks: Block[] = [];
  const lines = answer.replace(/\r\n/g, "\n").split("\n");
  let start = 0;
  for (let i = 0; i < lines.length; i++) {
    if (!lines[i].startsWith("```")) continue;
    const open = i;
    while (++i < lines.length && !/^```[ \t]*$/.test(lines[i])) {}
    if (i === lines.length) break;
    const before = lines.slice(start, open).join("\n").trim();
    if (before) blocks.push({ code: false, text: before });
    const id = /^```shellmind S([1-8])$/.exec(lines[open]);
    blocks.push({
      code: true,
      text: lines.slice(open + 1, i).join("\n"),
      target: id ? Number(id[1]) - 1 : undefined,
    });
    start = i + 1;
  }
  const tail = lines.slice(start).join("\n").trim();
  if (tail) blocks.push({ code: false, text: tail });
  return blocks;
}
export type Proposal = {
  index: number;
  target: number;
  source: Quote;
  text: string;
};
export function proposals(turn: Turn): Proposal[] {
  const blocks = parts(turn.answer);
  const seen = new Set<number>();
  const items: Proposal[] = [];
  for (const [index, block] of blocks.entries()) {
    const target = block.target;
    if (target === undefined) continue;
    if (!turn.quotes[target] || seen.has(target)) return [];
    seen.add(target);
    items.push({
      index,
      target,
      source: turn.quotes[target],
      text: turn.drafts[index] ?? block.text,
    });
  }
  // Never silently stage only part of a malformed multi-device response.
  const addressed = turn.answer.match(/^[ \t]*`{3,}[ \t]*shellmind/gim);
  if ((addressed?.length ?? 0) !== items.length) return [];
  return items;
}
