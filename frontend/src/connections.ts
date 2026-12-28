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
    },
    Serial: {
      kind: "Serial",
      device: "",
      baud: 115200,
      bits: 8,
      stops: 1,
      flow: "None",
      parity: "None",
    },
  };
  return { id: 0, version: 0, name: "", folder, config: configs[kind] };
}
export function pathOf(c: Catalog, id: number): string {
  const names: string[] = [];
  for (let i = 0; id && i < c.folders.length; i++) {
    const f = c.folders.find((x) => x[0] === id);
    if (!f) break;
    names.unshift(f[2]);
    id = f[1];
  }
  return names.join(" / ");
}
