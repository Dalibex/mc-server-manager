/** Mojang calls the test versions snapshots. */
export type VersionKind = "releases" | "snapshots";

/** The versions that match what the user writes. With 1.21, that one goes first, and then 1.21.11. With
 * 1.2, 1.2.5 goes before 1.21, and 26.1.2 goes last. */
export function findVersions(all: readonly string[], search: string): readonly string[] {
  const text = search.trim().toLowerCase();
  if (!text) return all;
  const rank = (version: string) => {
    if (version === text) return 0;
    if (version.startsWith(`${text}.`)) return 1;
    if (version.startsWith(text)) return 2;
    return version.includes(text) ? 3 : 4;
  };
  const found = all.map((version) => ({ version, rank: rank(version.toLowerCase()) }));
  return found
    .filter((one) => one.rank < 4)
    .sort((one, other) => one.rank - other.rank)
    .map((one) => one.version);
}
