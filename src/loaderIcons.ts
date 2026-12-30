import type { Server } from "./api";
import fabric from "./assets/loaders/fabric.png";
import forge from "./assets/loaders/forge.svg";
import neoforge from "./assets/loaders/neoforge.svg";
import paper from "./assets/loaders/paper.svg";
import unknown from "./assets/loaders/unknown.svg";
import vanilla from "./assets/loaders/vanilla.svg";

/** The picture of each type of server. */
export const LOADER_ICONS: Record<Server["loader"], string> = {
  vanilla,
  fabric,
  forge,
  neoforge,
  paper,
  unknown,
};
