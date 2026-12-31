import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  commandError,
  createAgentDeployment,
  deploymentError,
  MAX_DEPLOY_TARGETS,
} from "../src/agentDeploy";
import type { Session } from "../src/terminal";

function target(id = 1, text = "show version\nshow interfaces") {
  let version = 1;
  let output = "FW#";
  const respond = (next: string) => {
    output += next;
    version++;
  };
  const tab = {
    id,
    label: "FW" + id,
    profile: { config: { kind: "SSH" } },
    attempt: vi.fn(() => 1),
    inputPending: vi.fn(() => false),
    outputVersion: () => version,
    state: { status: "已连接", challenge: null },
    prompt: vi.fn(() => output.split("\n").at(-1)!),
    snapshot: () => ({ text: output, truncated: false }),
    input: vi.fn(async (line: string, valid?: () => boolean) => {
      if (valid && !valid()) return false;
      respond(line + "\nFW#");
      return true;
    }),
  } as unknown as Session;
  return { tab, attempt: 1, text, respond };
}
const authorized = () => true;

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

it("rejects controls, bidi tricks, excess lines and empty returns before dispatch", () => {
  for (const invalid of [
    "",
    " ",
    "\nshow",
    "show\n  \nnext",
    "show\n\n",
    "show\rnext",
    "a\tb",
    "\u001b[1m",
    "\u009bfoo",
    "\u200b",
    "show\u202Eevil",
    "a\u2028b",
    "x".repeat(8193),
    "show\n".repeat(101),
  ]) {
    expect(commandError(invalid)).toBeTruthy();
  }
  expect(commandError("display interface\r\n  description 核心链路\r\n")).toBe(
    "",
  );
});

it("takes an immutable per-target plan and queues independently, at most once per line", async () => {
  const a = target(1, "one\r\n  two\r\n"),
    b = target(2, "other");
  const d = createAgentDeployment();
  const pending = d.run([a, b], authorized);
  expect(d.running.value).toBe(true);
  expect(a.tab.input).toHaveBeenCalledWith("one\r", expect.any(Function));
  expect(b.tab.input).toHaveBeenCalledWith("other\r", expect.any(Function));
  a.text = "unexpected";
  await d.run([b], authorized);
  expect(b.tab.input).toHaveBeenCalledOnce();
  await vi.advanceTimersByTimeAsync(149);
  expect(a.tab.input).toHaveBeenCalledOnce();
  await vi.advanceTimersByTimeAsync(1);
  expect(a.tab.input).toHaveBeenLastCalledWith("  two\r", expect.any(Function));
  await vi.runAllTimersAsync();
  await pending;
  expect(d.running.value).toBe(false);
  expect(d.results.value).toMatchObject([
    { id: 1, sent: 2, total: 2, status: "sent" },
    { id: 2, sent: 1, total: 1, status: "sent" },
  ]);
  expect(JSON.stringify(d.results.value)).not.toContain("other");
});

it("checks all targets for duplicates and the device limit before any writes", async () => {
  const a = target(),
    d = createAgentDeployment();
  await d.run([a, a], authorized);
  expect(d.results.value[0].message).toContain("重复");
  await d.run(
    [a, ...Array.from({ length: MAX_DEPLOY_TARGETS }, (_, i) => target(i + 2))],
    authorized,
  );
  expect(d.results.value[0].status).toBe("failed");
  expect(a.tab.input).not.toHaveBeenCalled();
});

it("blocks nonterminal, changed or busy sessions and prompts requiring human attention", async () => {
  const a = target(1),
    b = target(2),
    c = target(3),
    d = target(4),
    e = target(5);
  a.tab.profile.config.kind = "RDP";
  vi.mocked(b.tab.attempt).mockReturnValue(2);
  c.tab.state.status = "已断开";
  d.tab.state.challenge = { algorithm: "", fingerprint: "" };
  vi.mocked(e.tab.inputPending).mockReturnValue(true);
  const batch = [a, b, c, d, e];
  const deploy = createAgentDeployment();
  await deploy.run(batch, authorized);
  for (const item of batch) expect(item.tab.input).not.toHaveBeenCalled();
  const t = target();
  for (const prompt of [
    "password:",
    "登录密码：",
    "---- More ----",
    "Are you sure? [Y/N]",
    "PS C:\\> unfinished",
    "PS C:\\> echo >",
    "Working 90%",
    "Destination filename [startup-config]",
    "",
    ">>",
    "Continue? [yes/no]",
    "[confirm]",
  ]) {
    vi.mocked(t.tab.prompt).mockReturnValue(prompt);
    expect(deploymentError(t)).toBeTruthy();
  }
  for (const prompt of [
    "[HUAWEI-GigabitEthernet0/1]",
    "HRP_M[FW1]",
    "<SW1>",
    "PS C:\\>",
    "user@server:~$",
    "router(config-if)#",
  ]) {
    vi.mocked(t.tab.prompt).mockReturnValue(prompt);
    expect(deploymentError(t)).toBe("");
  }
});

it("stops individual devices on reconnect, CLI rejection or interaction while peers continue", async () => {
  const a = target(1),
    b = target(2),
    c = target(3),
    d = target(4);
  const deploy = createAgentDeployment();
  const pending = deploy.run([a, b, c, d], authorized);
  vi.mocked(a.tab.attempt).mockReturnValue(2);
  b.respond("\n% Invalid input detected at '^' marker.\nFW#");
  c.respond("\nConfirm? [y/n]");
  await vi.runAllTimersAsync();
  await pending;
  for (const t of [a, b, c]) expect(t.tab.input).toHaveBeenCalledOnce();
  expect(deploy.results.value).toMatchObject([
    { id: 1, sent: 1, status: "stopped" },
    { id: 2, sent: 1, status: "failed" },
    { id: 3, sent: 1, status: "stopped" },
    { id: 4, sent: 2, status: "sent" },
  ]);
});

it("revokes deferred queue entries when cancelled and ignores an eventual resolution", async () => {
  const t = target(),
    d = createAgentDeployment();
  let resolve!: (value: boolean) => void;
  vi.mocked(t.tab.input).mockReturnValueOnce(new Promise((r) => (resolve = r)));
  const pending = d.run([t], authorized);
  const valid = vi.mocked(t.tab.input).mock.calls[0][1]!;
  expect(valid()).toBe(true);
  d.cancel();
  expect(valid()).toBe(false);
  await pending;
  resolve(true);
  await vi.runAllTimersAsync();
  expect(d.results.value[0]).toMatchObject({ sent: 0, status: "unknown" });
  expect(t.tab.input).toHaveBeenCalledOnce();
});

it("waits for fresh output instead of reusing a prompt and ignores errors from before this batch", async () => {
  const t = target(),
    d = createAgentDeployment();
  t.respond("\nError: an earlier failure\nFW#");
  vi.mocked(t.tab.input).mockResolvedValueOnce(true);
  const pending = d.run([t], authorized);
  await vi.advanceTimersByTimeAsync(1200);
  expect(t.tab.input).toHaveBeenCalledOnce();
  t.respond("show version\nFW#");
  await vi.runAllTimersAsync();
  await pending;
  expect(d.results.value[0]).toMatchObject({ sent: 2, status: "sent" });
});

it("cancels follow-up lines while waiting for an updated prompt", async () => {
  const t = target(),
    d = createAgentDeployment();
  const pending = d.run([t], authorized);
  await vi.advanceTimersByTimeAsync(20);
  d.cancel();
  await pending;
  expect(t.tab.input).toHaveBeenCalledOnce();
  expect(d.results.value[0]).toMatchObject({ sent: 1, status: "stopped" });
  expect(vi.getTimerCount()).toBe(0);
});

it("enforces the overall deadline even when each individual response is timely", async () => {
  const t = target(1, "display\n".repeat(100)),
    d = createAgentDeployment();
  vi.mocked(t.tab.input).mockImplementation(async (line) => {
    setTimeout(() => t.respond(line + "\nFW#"), 4000);
    return true;
  });
  const pending = d.run([t], authorized);
  await vi.advanceTimersByTimeAsync(60_200);
  await pending;
  expect(t.tab.input).toHaveBeenCalledTimes(15);
  expect(d.results.value[0]).toMatchObject({
    sent: 15,
    total: 100,
    status: "stopped",
  });
});

it("does not reuse stale prompts or replay queue timeouts, failures or exceptions", async () => {
  const a = target(1),
    b = target(2),
    c = target(3),
    d = target(4),
    e = target(5);
  const deploy = createAgentDeployment();
  vi.mocked(a.tab.input).mockResolvedValueOnce(true);
  vi.mocked(b.tab.input).mockReturnValueOnce(new Promise(() => {}));
  vi.mocked(c.tab.input).mockRejectedValueOnce(new Error("secret"));
  vi.mocked(d.tab.input).mockResolvedValueOnce(false);
  const pending = deploy.run([a, b, c, d, e], authorized);
  await vi.advanceTimersByTimeAsync(400);
  expect(deploy.results.value[4].status).toBe("sent");
  await vi.advanceTimersByTimeAsync(5000);
  await pending;
  for (const t of [a, b, c, d]) expect(t.tab.input).toHaveBeenCalledOnce();
  expect(vi.mocked(b.tab.input).mock.calls[0][1]!()).toBe(false);
  expect(deploy.results.value).toMatchObject([
    { sent: 1, status: "unknown" },
    { sent: 0, status: "unknown" },
    { sent: 0, status: "unknown" },
    { sent: 0, status: "failed" },
    { sent: 2, status: "sent" },
  ]);
  expect(JSON.stringify(deploy.results.value)).not.toContain("secret");
});

it("honors lost authorization at the queue boundary and between lines", async () => {
  const t = target(),
    d = createAgentDeployment();
  let allowed = false;
  await d.run([t], () => allowed);
  expect(t.tab.input).not.toHaveBeenCalled();
  allowed = true;
  const pending = d.run([t], () => allowed);
  allowed = false;
  expect(vi.mocked(t.tab.input).mock.calls[0][1]!()).toBe(false);
  await vi.runAllTimersAsync();
  await pending;
  expect(d.results.value[0]).toMatchObject({ sent: 1, status: "stopped" });
  expect(t.tab.input).toHaveBeenCalledOnce();
});
