type Scope = "app" | "terminal" | "library" | "split";
export type Action = { id: string; name: string; key: string; scope: Scope };
const group = (title: string, rows: string[][], scope: Scope = "app") => ({
  title,
  actions: rows.map(([id, name, key = ""]) => ({ id, name, key, scope })),
});
export const groups = [
  group("常规", [
    ["settings", "打开设置", "Ctrl+,"],
    ["find", "搜索已保存的会话", "Ctrl+P"],
    ["side", "切换连接栏", "Ctrl+Shift+B"],
    ["keys", "打开快捷键设置"],
    ["bar", "显示或隐藏快捷命令"],
  ]),
  group("连接与会话", [
    ["new", "新建连接", "Ctrl+Shift+N"],
    ["Terminal", "新建本地终端", "Ctrl+Shift+T"],
    ["SSH", "新建 SSH 连接"],
    ["Telnet", "新建 Telnet 连接"],
    ["RDP", "新建 RDP 连接"],
    ["Serial", "新建串口连接"],
    ["retry", "重新连接", "Ctrl+Shift+R"],
    ["disconnect", "断开当前连接"],
    ["address", "复制当前连接地址"],
    ["edit", "编辑当前会话配置"],
  ]),
  group("标签页", [
    ["next", "下一个标签", "Ctrl+Tab"],
    ["prev", "上一个标签", "Ctrl+Shift+Tab"],
    ["close", "关闭当前标签", "Ctrl+Shift+W"],
    ["left", "向左移动标签"],
    ["right", "向右移动标签"],
    ["others", "关闭其他标签"],
    ["after", "关闭右侧标签"],
    ["reopen", "重新打开最近关闭的标签"],
    ...Array.from({ length: 9 }, (_, i) => [
      "tab" + (i + 1),
      i === 8 ? "切换到最后一个标签" : "切换到第 " + (i + 1) + " 个标签",
      "Ctrl+" + (i + 1),
    ]),
  ]),
  group("分区与同步", [
    ["tile", "平铺或退出分区", "Ctrl+Shift+D"],
    ["sync", "开启或关闭同步输入", "Ctrl+Shift+S"],
    ["retile", "重新平铺"],
    ["join", "加入分区"],
    ["detach", "移出分区"],
  ]),
  group(
    "分区内",
    [
      ["nextPane", "下一个分区", "Alt+ArrowRight"],
      ["prevPane", "上一个分区", "Alt+ArrowLeft"],
      ["zoom", "放大或还原当前分区"],
    ],
    "split",
  ),
  group(
    "文本终端",
    [
      ["copy", "复制选中文本", "Ctrl+Shift+C"],
      ["paste", "粘贴文本", "Ctrl+Shift+V"],
      ["pasteLocalIp", "粘贴本地 IP 地址", "Alt+I"],
      ["all", "全选终端内容", "Ctrl+Shift+A"],
      ["search", "查找终端内容", "Ctrl+Shift+F"],
      ["clear", "清空终端显示"],
      ["larger", "增大终端字号", "Ctrl+="],
      ["smaller", "减小终端字号", "Ctrl+-"],
      ["normal", "恢复终端字号", "Ctrl+0"],
      ["up", "向上翻页", "Shift+PageUp"],
      ["down", "向下翻页", "Shift+PageDown"],
      ["top", "滚动到顶部", "Ctrl+Shift+Home"],
      ["bottom", "滚动到底部", "Ctrl+Shift+End"],
    ],
    "terminal",
  ),
  group(
    "会话列表",
    [
      ["open", "打开会话", "Enter"],
      ["rename", "编辑或重命名", "F2"],
      ["delete", "删除会话或文件夹", "Delete"],
      ["folder", "新建文件夹"],
      ["copyHost", "复制所选地址"],
      ["expand", "展开文件夹", "ArrowRight"],
      ["collapse", "收起文件夹", "ArrowLeft"],
    ],
    "library",
  ),
];
export const actions = groups.flatMap((g) => g.actions);
export const defaults = Object.fromEntries(
  actions.map((a) => [a.id, a.key]),
) as Record<string, string>;
export function chord(e: KeyboardEvent) {
  if (
    e.isComposing ||
    e.metaKey ||
    e.getModifierState?.("AltGraph") ||
    [
      "Control",
      "Shift",
      "Alt",
      "Meta",
      "Dead",
      "Process",
      "Unidentified",
    ].includes(e.key)
  )
    return "";
  let key =
    e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  if (e.code?.startsWith("Digit")) key = e.code.slice(5);
  if (e.key === "+") key = "=";
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key]
    .filter(Boolean)
    .join("+");
}
export function display(key: string) {
  return key
    .replace("ArrowLeft", "←")
    .replace("ArrowRight", "→")
    .replace("ArrowUp", "↑")
    .replace("ArrowDown", "↓");
}
export function invalid(key: string, scope: Scope) {
  if (/^Alt\+\d$/.test(key)) return "Alt + 数字已预留给快捷命令";
  if (
    [
      "Escape",
      "Tab",
      "Shift+Tab",
      "Alt+F4",
      "Alt+Tab",
      "Ctrl+Alt+Delete",
      "F11",
      "Ctrl+C",
      "Ctrl+Shift",
      "Backspace",
      "Shift+Backspace",
      "ArrowUp",
      "ArrowDown",
      "Home",
      "End",
    ].includes(key)
  )
    return "此按键已由系统或终端使用";
  if (
    !/^(Ctrl\+)?(Alt\+)?(Shift\+)?([A-Z0-9]|F([1-9]|1\d|2[0-4])|Arrow(Left|Right|Up|Down)|Home|End|Insert|Delete|Backspace|PageUp|PageDown|Tab|Space|Enter|[.,;'\x60/\\=\[\]\-])$/.test(
      key,
    )
  )
    return "暂不支持此按键";
  if (
    !/^(Ctrl\+|Alt\+|F\d|Shift\+Page)/.test(key) &&
    !(
      scope === "library" &&
      ["Enter", "Delete", "ArrowLeft", "ArrowRight"].includes(key)
    )
  )
    return "请组合 Ctrl、Alt 或使用功能键";
  return "";
}
export function conflicts(
  a: Action,
  key: string,
  bindings: Record<string, string>,
) {
  return key
    ? actions.filter(
        (b) =>
          b.id !== a.id &&
          bindings[b.id] === key &&
          (a.scope === b.scope ||
            a.scope === "app" ||
            b.scope === "app" ||
            ![a.scope, b.scope].includes("library")),
      )
    : [];
}
export function conflict(
  a: Action,
  key: string,
  bindings: Record<string, string>,
) {
  return conflicts(a, key, bindings)[0];
}
export function readKeys(data: unknown) {
  const keys = { ...defaults };
  if (!data || typeof data !== "object") return keys;
  for (const a of actions) {
    const v = (data as Record<string, unknown>)[a.id];
    if (typeof v === "string" && (!v || !invalid(v, a.scope))) keys[a.id] = v;
  }
  // New defaults must not displace a shortcut saved by an older version.
  for (const a of actions)
    if (!(a.id in data) && conflict(a, keys[a.id], keys)) keys[a.id] = "";
  for (const a of actions) if (conflict(a, keys[a.id], keys)) keys[a.id] = "";
  return keys;
}
export function matchKey(
  key: string,
  bindings: Record<string, string>,
  scope: Scope,
  split = false,
) {
  if (!key) return;
  return actions.find(
    (a) =>
      bindings[a.id] === key &&
      (a.scope === "app" ||
        a.scope === scope ||
        (split && a.scope === "split" && scope !== "library")),
  )?.id;
}
export type Quick = { name: string; text: string; description: string };
export function validCommand(c: Quick) {
  return (
    c &&
    typeof c.name === "string" &&
    c.name.trim().length > 0 &&
    c.name.length <= 32 &&
    typeof c.description === "string" &&
    c.description.length <= 120 &&
    typeof c.text === "string" &&
    c.text.trim().length > 0 &&
    c.text.length <= 8192 &&
    !/[\x00-\x09\x0b-\x1f\x7f-\x9f\u2028\u2029]/.test(c.text)
  );
}
export function readCommands(data: unknown): (Quick | null)[] {
  return Array.from({ length: 10 }, (_, i) => {
    const old = Array.isArray(data) ? data[i] : null;
    if (!old) return null;
    // Existing slots predate descriptions and may contain obsolete sending options.
    const command = {
      name: old.name,
      text: old.text,
      description: old.description ?? "",
    };
    return validCommand(command) ? command : null;
  });
}
