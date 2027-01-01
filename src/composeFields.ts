import type { ComposeOption, ComposeOptions, GameOptions } from "./api";
import { fieldsOf, type Control, type Field } from "./gameFields";

export interface ComposeField extends Omit<Field, "group"> {
  /** What the server uses now. */
  value: string;
  /** Where the value comes from. An option that is not in the file has the value that the server
   * already uses, or the one of the image. If the app cannot read the server, that one is only sure
   * for a new server. */
  origin: "file" | "server" | "image" | "newServer";
  obstacle: ComposeOption["obstacle"];
}

/** An option that the image writes in `server.properties` has the same field as there. */
type Known = ({ property: string } | { control: Control; texts: string }) & {
  /** What the image or the game uses without the option. */
  usual: string;
};

export const DEFAULT_KIND = "VANILLA";
export const DEFAULT_VERSION = "LATEST";

// https://docker-minecraft-server.readthedocs.io/en/latest/variables/
const KNOWN = {
  basic: {
    MEMORY: { control: { kind: "memory" }, texts: "memory", usual: "1G" },
    MAX_PLAYERS: { property: "max-players", usual: "20" },
    DIFFICULTY: { property: "difficulty", usual: "easy" },
    MOTD: { property: "motd", usual: "" },
    VIEW_DISTANCE: { property: "view-distance", usual: "10" },
    PVP: { property: "pvp", usual: "true" },
    ENABLE_WHITELIST: { property: "white-list", usual: "false" },
    ONLINE_MODE: { property: "online-mode", usual: "true" },
  },
  advanced: {
    SIMULATION_DISTANCE: { property: "simulation-distance", usual: "10" },
    ENABLE_COMMAND_BLOCK: { property: "enable-command-block", usual: "false" },
    ALLOW_FLIGHT: { property: "allow-flight", usual: "false" },
    JVM_OPTS: { control: { kind: "text" }, texts: "jvm-opts", usual: "" },
    USE_AIKAR_FLAGS: { control: { kind: "switch" }, texts: "aikar-flags", usual: "false" },
  },
} as const satisfies Record<string, Record<string, Known>>;
export type ComposeGroup = keyof typeof KNOWN;

/** The image writes this message in a new server. */
function usualMessage({ value, obstacle }: ComposeOption) {
  if (value === null && obstacle) return "";
  const kind = (value ?? DEFAULT_KIND).toLowerCase();
  return `A ${kind.charAt(0).toUpperCase()}${kind.slice(1)} Minecraft Server powered by Docker`;
}

/** `used` has the options in the `server.properties` of the server, if the app can read it. The image
 * writes there only the ones that the Compose file has, so the other ones keep their value. */
export function composeFields(
  all: ComposeOptions,
  used: GameOptions | null,
  group: ComposeGroup,
): ComposeField[] {
  return Object.entries<Known>(KNOWN[group]).flatMap(([key, known]): ComposeField[] => {
    const option = all.options[key];
    if (!option) return [];
    const { obstacle } = option;
    const usual = key === "MOTD" ? usualMessage(all.kind) : known.usual;
    const inServer = "property" in known ? used?.[known.property] : undefined;
    const isInFile = option.value !== null || obstacle !== null;
    const value = isInFile ? (option.value ?? "") : (inServer ?? usual);
    const fromImage = "property" in known && !used ? "newServer" : "image";
    const outside = inServer === undefined ? fromImage : "server";
    const origin = isInFile ? "file" : outside;
    const [field] = "property" in known ? fieldsOf({ [known.property]: value || usual }) : [known];
    return [{ key, control: field.control, texts: field.texts, value, origin, obstacle }];
  });
}

/** What the file has for each option that the user can change. Any value for an option that is not
 * there is a change, also the one that the server uses now. */
export const changeable = (fields: readonly ComposeField[]): Record<string, string | null> =>
  Object.fromEntries(
    fields
      .filter(({ obstacle }) => !obstacle)
      .map(({ key, value, origin }) => [key, origin === "file" ? value : null]),
  );
