import { invoke } from "@tauri-apps/api/core";
import type { Resource } from "./agentPreview";
export const uid = () => crypto.randomUUID();
export const wait = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms));
export type Skill = {
  name: string;
  description: string;
  path: string;
  enabled: boolean;
  body: string;
};
export type Capability = {
  kind: "tools" | "resources" | "prompts";
  name: string;
  description?: string;
  uri?: string;
  inputSchema?: Record<string, unknown>;
  arguments?: { name: string; required?: boolean }[];
};
export type Server = {
  id: string;
  name: string;
  kind: "stdio" | "http";
  address: string;
  args: string[];
  env: Record<string, string>;
  token: string;
  cwd: string;
  enabled: boolean;
  items: Capability[];
  allowed: string[];
  readOnly: string[];
};
export type Extras = { skills: Skill[]; servers: Server[] };
export const keyOf = (item: Capability) =>
  item.kind + ":" + (item.uri || item.name);
export function parseSkill(path: string, text: string): Skill {
  const match = text
    .replace(/^\uFEFF/, "")
    .match(/^---\r?\n([\s\S]*?)\r?\n---\s*\r?\n([\s\S]+)$/);
  if (!match || text.length > 64000)
    throw Error("请选择包含名称、说明和正文的 SKILL.md（最多 64000 字符）");
  const field = (name: string) =>
    match[1]
      .match(new RegExp("^" + name + ":\\s*(.+)$", "m"))?.[1]
      ?.trim()
      .replace(/^["']|["']$/g, "") || "";
  const name = field("name"),
    description = field("description");
  if (
    !/^[\p{L}\p{N}_.-]{1,64}$/u.test(name) ||
    !description ||
    !match[2].trim()
  )
    throw Error("请检查 Skill 的 name、description 和正文");
  return { name, description, path, body: match[2].trim(), enabled: true };
}
export async function readSkill(path: string) {
  const text = await invoke<string>("library", {
    root: path,
    query: "",
    line: 0,
  });
  return parseSkill(path, text);
}
import { structured, documentText } from "./agentDocuments";
export async function attachment(f: Resource) {
  if (!f.file) return { type: "text", text: f.name + "\n" + (f.text || "") };
  if (
    /^image\/(png|jpeg|webp)$/.test(f.file.type) &&
    f.file.size <= 3 * 1024 * 1024
  ) {
    const url = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result));
      reader.onerror = () => reject(Error("读取图片失败"));
      reader.readAsDataURL(f.file!);
    });
    return { type: "image_url", image_url: { url } };
  }
  if (structured(f.name)) {
    if (f.file.size > 16 * 1024 * 1024) throw Error(f.name + " 超过 16 MiB");
    return {
      type: "text",
      text:
        f.name +
        "\n" +
        (await documentText(f.name, await f.file.arrayBuffer())),
    };
  }
  if (f.file.size > 512 * 1024)
    throw Error(f.name + " 超过 512 KB，请改用知识库分段读取");
  const text = await f.file.text();
  if (
    text.includes("\0") ||
    text.includes("�") ||
    /\.(pdf|docx?|xlsx?|zip|png|jpe?g|webp)$/i.test(f.name)
  )
    throw Error(f.name + " 无法解析，请提供 UTF-8 文本或 3 MB 内的图片");
  return { type: "text", text: f.name + "\n" + text };
}
export async function closeBridge(id: string) {
  await invoke("close_bridge", { id }).catch(() => {});
}
export class Mcp {
  id = uid();
  private serial = 0;
  private closed = false;
  private version = "2025-06-18";
  constructor(private server: Server) {}
  async rpc(method: string, params: unknown = {}) {
    if (this.closed) throw Error("服务已断开");
    const id = ++this.serial;
    const data = {
      jsonrpc: "2.0",
      id: method.startsWith("notifications/") ? undefined : id,
      method,
      params,
    };
    const result = await invoke<Record<string, unknown>>("bridge", {
      id: this.id,
      config: id === 1 ? this.server : null,
      data,
      version: this.version,
    });
    if (this.closed) throw Error("已撤销服务");
    return result;
  }
  async discover() {
    const init = await this.rpc("initialize", {
      protocolVersion: this.version,
      capabilities: {},
      clientInfo: { name: "ShellMind", version: "1.0" },
    });
    const caps = init.capabilities as Record<string, unknown>;
    if (!caps || typeof init.protocolVersion !== "string")
      throw Error("服务未返回协议版本或能力");
    this.version = init.protocolVersion;
    await this.rpc("notifications/initialized");
    const items: Capability[] = [];
    for (const kind of ["tools", "resources", "prompts"] as const) {
      if (!caps[kind]) continue;
      let cursor: unknown;
      for (let page = 0; page < 16; page++) {
        const result = await this.rpc(kind + "/list", { cursor });
        if (!Array.isArray(result[kind])) throw Error("服务能力清单无效");
        for (const item of result[kind] as Capability[]) {
          if (typeof item?.name !== "string" || items.length >= 256)
            throw Error("能力无效或超过 256 项");
          const cap = { ...item, kind };
          if (items.some((c) => keyOf(c) === keyOf(cap)))
            throw Error("服务返回了重名项");
          items.push(cap);
        }
        cursor = result.nextCursor;
        if (!cursor) break;
      }
    }
    return items;
  }
  async use(item: Capability, args: Record<string, unknown>) {
    const current = (await this.discover()).find(
      (i) => keyOf(i) === keyOf(item),
    );
    if (JSON.stringify(item) !== JSON.stringify(current))
      throw Error("工具定义已变化，请重新测试连接和授权");
    if (item.kind === "resources")
      return this.rpc("resources/read", { uri: item.uri });
    if (item.kind === "tools") {
      const schema = item.inputSchema;
      if (!schema || schema.type !== "object")
        throw Error("MCP 工具未提供对象参数定义");
      if (
        Array.isArray(schema.required) &&
        schema.required.some((k) => !Object.hasOwn(args, k))
      )
        throw Error("缺少 MCP 必填参数");
      const rules = schema.properties as
        Record<string, { type?: string; enum?: unknown[] }> | undefined;
      for (const [k, v] of Object.entries(args)) {
        const spec = rules && Object.hasOwn(rules, k) ? rules[k] : undefined;
        if (!spec && schema.additionalProperties === false)
          throw Error("MCP 参数超出定义");
        if (Array.isArray(spec?.enum) && !spec.enum.includes(v))
          throw Error("MCP 参数不在允许选项中");
        const type = Array.isArray(v)
          ? "array"
          : v === null
            ? "null"
            : typeof v;
        if (
          typeof spec?.type === "string" &&
          (spec.type === "integer" ? !Number.isInteger(v) : type !== spec.type)
        )
          throw Error("MCP 参数类型不匹配");
      }
    } else if (item.arguments?.some((a) => a.required && !args[a.name]))
      throw Error("请填写模板的必填参数");
    return this.rpc(item.kind === "tools" ? "tools/call" : "prompts/get", {
      name: item.name,
      arguments: args,
    });
  }
  close() {
    this.closed = true;
    return closeBridge(this.id);
  }
}
export type Target = { session: number; attempt: number };
export type Result = {
  commandId: number;
  status: string;
  output: string;
  outcome: string;
  durationMs: number;
  attribution: string;
  truncated: boolean;
};
export type History = {
  target: Target;
  entries: { seq: number; text: string; time: number; kind: string }[];
  gaps: number[][];
  hasMore: boolean;
  highWatermark: number;
  nextCursor: number;
};
export const targetKey = (t: Target) => t.session + "." + t.attempt;
export async function command(
  run: string,
  target: Target,
  cmd: string,
  approved: boolean,
  check: () => void,
  timeout = 30000,
  paging = false,
  onQueue?: (busy: boolean) => void,
  expectedSeq?: number,
) {
  const request = {
    run,
    target,
    requestId: uid(),
    command: cmd,
    timeoutMs: timeout,
    paging,
    expectedSeq,
  };
  let id = 0;
  for (let n = 0; !id; n++) {
    check();
    try {
      id = await invoke<number>("execute_command", { request, approved });
    } catch (e) {
      if (
        (String(e) === "会话占用" && n < 300) ||
        (String(e) === "等待终端解析" && n < 30)
      ) {
        onQueue?.(true);
        await wait(180);
        continue;
      }
      throw e;
    }
  }
  check();
  onQueue?.(false);
  for (;;) {
    check();
    const r = await invoke<Result>("get_command", { id });
    if (r.status !== "running") return r;
    await wait(120);
  }
}
export type PyEvent = {
  kind: string;
  data: unknown;
  text: string;
  name: string;
  command: string;
  timeout: number;
  options: Partial<History>;
};
export async function runPython(
  id: string,
  path: string,
  script: string,
  sessions: string[],
  process: (event: PyEvent) => Promise<unknown>,
  check: () => void,
  aliases: Record<string, string> = {},
) {
  const start = Date.now();
  let data: unknown = { script, sessions, aliases, params: {} };
  try {
    for (let n = 0; n < 5000; n++) {
      check();
      if (Date.now() - start > 3600000) throw Error("运行时间超过一小时");
      const event = await invoke<PyEvent>("bridge", {
        id,
        config: n ? null : { kind: "python", address: path },
        data,
      });
      check();
      if (event.kind === "done") return;
      if (event.kind === "error") throw Error(event.text);
      if (
        !["print", "record", "check", "execute", "history"].includes(event.kind)
      )
        throw Error("脚本返回无效请求");
      const result = await process(event);
      data = ["print", "record"].includes(event.kind)
        ? null
        : { value: result ?? null };
    }
    throw Error("已达到脚本事件上限");
  } finally {
    await closeBridge(id);
  }
}
