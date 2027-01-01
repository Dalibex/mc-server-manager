import type { GameOptions } from "./api";
import { dockerMemory } from "./memory";

export const GROUPS = ["basic", "access", "world", "performance", "network", "pack", "other"] as const;
export type Group = (typeof GROUPS)[number];

/** How the interface asks for a value. The core checks it again before it writes the file. */
export type Control =
  | { kind: "motd" | "text" | "switch" | "memory" }
  | { kind: "number"; min: number; max: number }
  | { kind: "choice"; choices: readonly string[]; isOld: boolean };

export interface Field {
  key: string;
  group: Group;
  control: Control;
  /** The name of its texts. Without it, the user sees the name in the file. */
  texts: string | null;
}

const MOST = 2_147_483_647;

/** The options that the app explains, in the order in which it shows them. A range is for numbers.
 * The words of a list are translated. */
const EXPLAINED: Record<
  Exclude<Group, "other">,
  Record<string, readonly [number, number] | readonly string[] | null>
> = {
  basic: {
    motd: null,
    "max-players": [1, 10_000],
    difficulty: ["peaceful", "easy", "normal", "hard"],
    gamemode: ["survival", "creative", "adventure", "spectator"],
    "force-gamemode": null,
    hardcore: null,
    pvp: null,
  },
  access: {
    "online-mode": null,
    "white-list": null,
    "enforce-whitelist": null,
    "enforce-secure-profile": null,
    "prevent-proxy-connections": null,
    "hide-online-players": null,
    "log-ips": null,
    "player-idle-timeout": [0, MOST],
    "op-permission-level": [0, 4],
    "spawn-protection": [0, MOST],
  },
  world: {
    "level-name": null,
    "level-seed": null,
    "level-type": null,
    "generate-structures": null,
    "max-world-size": [1, 29_999_984],
    "allow-nether": null,
    "spawn-monsters": null,
    "spawn-animals": null,
    "spawn-npcs": null,
    "allow-flight": null,
    "enable-command-block": null,
  },
  performance: {
    "view-distance": [2, 32],
    "simulation-distance": [2, 32],
    "entity-broadcast-range-percentage": [10, 1000],
    "pause-when-empty-seconds": [-1, MOST],
    // The largest number of Java, which some people write to turn it off
    "max-tick-time": [-1, 2 ** 63],
    "network-compression-threshold": [-1, MOST],
    "sync-chunk-writes": null,
    "region-file-compression": ["deflate", "lz4", "none"],
  },
  network: {
    "server-port": [1, 65_534],
    "server-ip": null,
    "enable-status": null,
    "enable-rcon": null,
    "rcon.port": [1, 65_534],
    "enable-query": null,
    "query.port": [1, 65_534],
    "accepts-transfers": null,
    "rate-limit": [0, MOST],
  },
  pack: {
    "resource-pack": null,
    "resource-pack-sha1": null,
    "require-resource-pack": null,
    "resource-pack-prompt": null,
  },
};

const isNumbers = (values: readonly unknown[]): values is readonly [number, number] =>
  typeof values[0] === "number";

/** They can be the word `true`, and are still a text. */
const TEXTS = new Set([
  "level-name",
  "level-seed",
  "level-type",
  "resource-pack",
  "resource-pack-prompt",
  "resource-pack-sha1",
  "server-ip",
]);

function controlOf(
  key: string,
  value: string,
  values: readonly [number, number] | readonly string[] | null,
): Control {
  if (key === "motd") return { kind: "motd" };
  if (TEXTS.has(key)) return { kind: "text" };
  // Each version of the game adds switches, and their value tells them from a text
  if (value === "true" || value === "false") return { kind: "switch" };
  if (!values) return { kind: "text" };
  if (isNumbers(values)) return { kind: "number", min: values[0], max: values[1] };
  // Before Minecraft 1.14, the file has the position in the list
  return { kind: "choice", choices: values, isOld: /^\d$/.test(value) };
}

/** Reads a switch as the game does: only that word, also in capital letters, is true. */
export const isTrue = (value: string) => value.toLowerCase() === "true";

/** The fields for the options that the file has. Each version of the game has its own ones. */
export function fieldsOf(options: GameOptions): Field[] {
  const explained = GROUPS.flatMap((group) =>
    group === "other"
      ? []
      : Object.entries(EXPLAINED[group]).flatMap(([key, values]): Field[] => {
          const value = options[key];
          if (value === undefined) return [];
          const control = controlOf(key, value, values);
          return [{ key, group, control, texts: key.replace(".", "-") }];
        }),
  );
  const known = new Set(explained.map(({ key }) => key));
  const other = Object.entries(options).flatMap(([key, value]): Field[] =>
    known.has(key) || value === undefined
      ? []
      : [{ key, group: "other", control: controlOf(key, value, null), texts: null }],
  );
  return [...explained, ...other];
}

/** Whether the server has never started. The game writes all its options then, and every version has
 * this one. Until then, the file only has what the app wrote for a new server. */
export const isNew = (options: GameOptions) => options["level-name"] === undefined;

/** Whether a value fits its field, with the rules of the box of the browser. */
export function isValid({ control }: Pick<Field, "control">, value: string): boolean {
  if (control.kind === "memory") return dockerMemory(value) !== null;
  if (control.kind !== "number") return true;
  const number = Number(value);
  const isWhole = value.trim() !== "" && Number.isInteger(number);
  return isWhole && number >= control.min && number <= control.max;
}

/** Every name that needs a title and an explanation in each language. */
export const EXPLAINED_TEXTS = Object.values(EXPLAINED).flatMap((fields) =>
  Object.keys(fields).map((key) => key.replace(".", "-")),
);
