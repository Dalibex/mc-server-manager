// Writes `latest.json`, which tells the installed apps where the new version is. It first checks
// that they will accept the installers.
// Use: node latest.mjs <folder with the installers and their .sig files> <repository>
import { readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";
import { checkSignature } from "./signature.mjs";

/** The names that the updater of Tauri gives to each system. */
const PLATFORMS = { "windows-x86_64": "-setup.exe", "linux-x86_64": ".deb" };

/** `read` returns the bytes of a file, and `check` throws if a signature is not good. */
export function latest({ files, read, check, version, repository, date }) {
  const platforms = Object.entries(PLATFORMS).map(([platform, end]) => {
    const found = files.filter((file) => file.endsWith(end));
    if (found.length !== 1) throw new Error(`${platform} needs one file, and there are ${found.length}`);
    const [file] = found;
    if (!files.includes(`${file}.sig`)) throw new Error(`${file} has no signature`);
    const signature = read(`${file}.sig`).toString("utf8").trim();
    check({ file: read(file), signature, version });
    // GitHub changes the spaces of a name
    const name = encodeURIComponent(basename(file).replaceAll(" ", "."));
    const url = `https://github.com/${repository}/releases/download/v${version}/${name}`;
    return [platform, { signature, url }];
  });
  return { version, pub_date: date.toISOString(), platforms: Object.fromEntries(platforms) };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [folder, repository] = process.argv.slice(2);
  const app = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
  const { pubkey } = app.plugins.updater;
  const answer = latest({
    files: readdirSync(folder, { recursive: true }).map((file) => join(folder, file)),
    read: readFileSync,
    check: (signed) => checkSignature({ ...signed, pubkey }),
    version: app.version,
    repository,
    date: new Date(),
  });
  console.log(JSON.stringify(answer, null, 2));
}
