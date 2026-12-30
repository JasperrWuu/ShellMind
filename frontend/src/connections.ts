export const protocols = [
  ["SquareTerminal", "Terminal"],
  ["LockKeyhole", "SSH"],
  ["Globe", "Telnet"],
  ["Monitor", "RDP"],
  ["Cable", "Serial"],
] as const;
export type Kind = (typeof protocols)[number][1];
type Network = { host: string; port: number };
export type Config =
  | { kind: "Terminal"; shell: string; cwd: string }
  | ({ kind: "SSH"; user: string; key: string | null } & Network)
  | ({ kind: "Telnet"; user: string } & Network)
  | ({
      kind: "RDP";
      user: string;
      resolution: string;
      fullscreen: boolean;
      clipboard: boolean;
      systemKeys: "remote" | "local" | "fullscreen";
    } & Network)
  | {
      kind: "Serial";
      device: string;
      baud: number;
      bits: number;
      stops: number;
      flow: string;
      parity: string;
    };
export type Profile = {
  id: number;
  version: number;
  hasSecret?: boolean;
  name: string;
  folder: number;
  config: Config;
};
export type Catalog = {
  profiles: Profile[];
  folders: [number, number, string][];
};
export function address(c: Config) {
  if (c.kind === "Terminal") return c.shell;
  if (c.kind === "Serial") return c.device;
  return (c.host.includes(":") ? "[" + c.host + "]" : c.host) + ":" + c.port;
}
export function defaults(kind: Kind, folder: number): Profile {
  const configs: Record<Kind, Config> = {
    Terminal: { kind: "Terminal", shell: "PowerShell", cwd: "" },
    SSH: { kind: "SSH", host: "", port: 22, user: "", key: null },
    Telnet: { kind: "Telnet", user: "", host: "", port: 23 },
    RDP: {
      kind: "RDP",
      host: "",
      port: 3389,
      user: "",
      resolution: "auto",
      fullscreen: false,
      clipboard: false,
      systemKeys: "remote",
    },
    Serial: {
      kind: "Serial",
      device: "",
      baud: 9600,
      bits: 8,
      stops: 1,
      flow: "None",
      parity: "None",
    },
  };
  return { id: 0, version: 0, name: "", folder, config: configs[kind] };
}
type Folder = Catalog["folders"][number];
export type Row =
  | { depth: number; folder: Folder; path: string; profile?: never }
  | { depth: number; profile: Profile; folder?: never; path?: never };

// The picker shows all folders. The sidebar starts below Sessions and
// includes profiles only in expanded branches.
export function treeRows(c: Catalog, expanded?: Set<number>, root = 1) {
  const folders = new Map<number, Folder[]>();
  const profiles = new Map<number, Profile[]>();
  for (const f of c.folders) {
    if (!folders.has(f[1])) folders.set(f[1], []);
    folders.get(f[1])!.push(f);
  }
  if (expanded)
    for (const p of c.profiles) {
      if (!profiles.has(p.folder)) profiles.set(p.folder, []);
      profiles.get(p.folder)!.push(p);
    }
  const rows: Row[] = [];
  function visit(parent: number, depth: number, prefix: string) {
    for (const folder of folders.get(parent) ?? []) {
      const path = prefix ? prefix + " / " + folder[2] : folder[2];
      rows.push({ depth, folder, path });
      if (!expanded || expanded.has(folder[0]))
        visit(folder[0], depth + 1, path);
    }
    for (const profile of profiles.get(parent) ?? [])
      rows.push({ depth, profile });
  }
  visit(expanded ? root : 0, 0, expanded ? pathOf(c, root) : "");
  return rows;
}

export function sameLogin(a: Config, b: Config) {
  return (
    "host" in a &&
    "host" in b &&
    a.kind === b.kind &&
    a.host === b.host &&
    a.port === b.port &&
    a.user === b.user &&
    (a.kind !== "SSH" || (b.kind === "SSH" && a.key === b.key))
  );
}
function pathOf(c: Catalog, id: number): string {
  const names: string[] = [];
  for (let i = 0; id && i < c.folders.length; i++) {
    const f = c.folders.find((x) => x[0] === id);
    if (!f) break;
    names.unshift(f[2]);
    id = f[1];
  }
  return names.join(" / ");
}
