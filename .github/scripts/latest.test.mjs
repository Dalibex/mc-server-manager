import { expect, test } from "vitest";
import { latest } from "./latest.mjs";

const exe = "installers/nsis/MC Server Manager_0.3.0_x64-setup.exe";
const deb = "installers/deb/MC Server Manager_0.3.0_amd64.deb";
const files = [exe, `${exe}.sig`, deb, `${deb}.sig`];
const write = (files) =>
  latest({
    files,
    read: (file) => `signature of ${file}\n`,
    notes: "- Something new.\n",
    tag: "v0.3.0",
    repository: "owner/name",
    date: new Date(0),
  });

test("points to the files of the release, with the names that GitHub gives them", () => {
  const folder = "https://github.com/owner/name/releases/download/v0.3.0";
  expect(write(files)).toEqual({
    version: "0.3.0",
    notes: "- Something new.",
    pub_date: "1970-01-01T00:00:00.000Z",
    platforms: {
      "windows-x86_64": {
        signature: `signature of ${exe}.sig`,
        url: `${folder}/MC.Server.Manager_0.3.0_x64-setup.exe`,
      },
      "linux-x86_64": {
        signature: `signature of ${deb}.sig`,
        url: `${folder}/MC.Server.Manager_0.3.0_amd64.deb`,
      },
    },
  });
});

test("fails without a system or a signature, because the apps could not update", () => {
  expect(() => write([exe, `${exe}.sig`])).toThrow("linux-x86_64 needs one file");
  expect(() => write([exe, deb, `${deb}.sig`])).toThrow("has no signature");
  expect(() => write([...files, `other${exe}`])).toThrow("there are 2");
});
