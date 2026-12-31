// Writes `latest.json`, which tells the installed apps where the new version is.
// Use: node latest.mjs <folder with the installers and their .sig files> <notes> <tag> <repository>
import { readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

/** The names that the updater of Tauri gives to each system. */
const PLATFORMS = { "windows-x86_64": "-setup.exe", "linux-x86_64": ".deb" };

export function latest({ files, read, notes, tag, repository, date }) {
  const platforms = Object.entries(PLATFORMS).map(([platform, end]) => {
    const found = files.filter((file) => file.endsWith(end));
    if (found.length !== 1) throw new Error(`${platform} needs one file, and there are ${found.length}`);
    const signature = `${found[0]}.sig`;
    if (!files.includes(signature)) throw new Error(`${found[0]} has no signature`);
    // GitHub changes the spaces of a name
    const name = encodeURIComponent(basename(found[0]).replaceAll(" ", "."));
    const url = `https://github.com/${repository}/releases/download/${tag}/${name}`;
    return [platform, { signature: read(signature).trim(), url }];
  });
  return {
    version: tag.replace(/^v/, ""),
    notes: notes.trim(),
    pub_date: date.toISOString(),
    platforms: Object.fromEntries(platforms),
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [folder, notes, tag, repository] = process.argv.slice(2);
  const files = readdirSync(folder, { recursive: true }).map((file) => join(folder, file));
  const read = (file) => readFileSync(file, "utf8");
  const answer = latest({ files, read, notes: read(notes), tag, repository, date: new Date() });
  console.log(JSON.stringify(answer, null, 2));
}
