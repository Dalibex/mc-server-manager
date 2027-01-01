import { shallowReactive } from "vue";
import type { GameVersions, NewServerPlan, Proposal } from "./api";
import { parseWhole } from "./wholeNumber";

export const PORTS = { min: 1, max: 65534 };

/** What the user has chosen. Without a value, the app proposes one. */
export interface NewServerForm {
  name: string;
  version: string | null;
  memoryMb: number | null;
  /** As the user writes it. */
  port: string | null;
  acceptsEula: boolean;
}

export const emptyForm = (): NewServerForm => ({
  name: "",
  version: null,
  memoryMb: null,
  port: null,
  acceptsEula: false,
});

/** It stays here when the user goes to another page, and after a creation that fails. */
export const newServerForm = shallowReactive(emptyForm());
export const clearNewServerForm = () => void Object.assign(newServerForm, emptyForm());

/** The version that the user has chosen, if Mojang has it. */
export function versionOf({ version }: NewServerForm, versions: GameVersions | null) {
  if (!versions) return null;
  const { releases, snapshots } = versions;
  if (version === null) return releases[0] ?? null;
  return releases.includes(version) || snapshots.includes(version) ? version : null;
}

export const portOf = ({ port }: NewServerForm, proposal: Proposal | null) =>
  port === null ? (proposal?.port ?? null) : parseWhole(port, PORTS.min, PORTS.max);

/** What to create, or nothing while something is missing. The core checks the name. */
export function planOf(
  form: NewServerForm,
  versions: GameVersions | null,
  proposal: Proposal | null,
): NewServerPlan | null {
  const version = versionOf(form, versions);
  const port = portOf(form, proposal);
  const memoryMb = form.memoryMb ?? proposal?.memoryMb;
  if (version === null || port === null || memoryMb === undefined) return null;
  return { name: form.name, version, memoryMb, port, acceptsEula: form.acceptsEula };
}
