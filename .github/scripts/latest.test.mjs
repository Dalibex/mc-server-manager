import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { expect, test } from "vitest";
import { latest } from "./latest.mjs";
import { checkSignature } from "./signature.mjs";

const exe = "installers/nsis/MC Server Manager_0.3.0_x64-setup.exe";
const deb = "installers/deb/MC Server Manager_0.3.0_amd64.deb";
const files = [exe, `${exe}.sig`, deb, `${deb}.sig`];
const write = (files, check = () => {}) =>
  latest({
    files,
    read: (file) => Buffer.from(`bytes of ${file}\n`),
    check,
    version: "0.3.0",
    repository: "owner/name",
    date: new Date(0),
  });

test("points to the files of the release, with the names that GitHub gives them", () => {
  const folder = "https://github.com/owner/name/releases/download/v0.3.0";
  expect(write(files)).toEqual({
    version: "0.3.0",
    pub_date: "1970-01-01T00:00:00.000Z",
    platforms: {
      "windows-x86_64": {
        signature: `bytes of ${exe}.sig`,
        url: `${folder}/MC.Server.Manager_0.3.0_x64-setup.exe`,
      },
      "linux-x86_64": {
        signature: `bytes of ${deb}.sig`,
        url: `${folder}/MC.Server.Manager_0.3.0_amd64.deb`,
      },
    },
  });
});

test("fails without a system or a good signature, because the apps could not update", () => {
  expect(() => write([exe, `${exe}.sig`])).toThrow("linux-x86_64 needs one file");
  expect(() => write([exe, deb, `${deb}.sig`])).toThrow("has no signature");
  expect(() => write([...files, `other${exe}`])).toThrow("there are 2");
  const refuse = () => {
    throw new Error("another key");
  };
  expect(() => write(files, refuse)).toThrow("another key");
});

/** Signs as `tauri signer sign` does. */
function maker(name) {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const id = Buffer.from(name.padEnd(8));
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  const encode = (...lines) => Buffer.from(`${lines.join("\n")}\n`).toString("base64");
  const join = (...parts) => Buffer.concat(parts).toString("base64");
  return {
    pubkey: encode("untrusted comment: key", join(Buffer.from("Ed"), id, raw)),
    sign(file, comment) {
      const bytes = sign(null, createHash("blake2b512").update(file).digest(), privateKey);
      const last = sign(null, Buffer.concat([bytes, Buffer.from(comment)]), privateKey);
      const line = join(Buffer.from("ED"), id, bytes);
      return encode("untrusted comment: file", line, `trusted comment: ${comment}`, join(last));
    },
  };
}

test("accepts only the signature that the installed apps accept", () => {
  const ours = maker("ours");
  const file = Buffer.from("installer");
  const comment = "timestamp:1\tfile:setup.exe\tversion:0.3.0";
  const signature = ours.sign(file, comment);
  const check = (changes) => () =>
    checkSignature({ file, signature, pubkey: ours.pubkey, version: "0.3.0", ...changes });
  expect(check({})).not.toThrow();
  expect(check({ pubkey: maker("theirs").pubkey })).toThrow("another key");
  // The same name, but not the same key
  expect(check({ pubkey: maker("ours").pubkey })).toThrow("another file");
  expect(check({ file: Buffer.from("changed") })).toThrow("another file");
  expect(check({ version: "0.4.0" })).toThrow("not for version 0.4.0");
  const text = Buffer.from(signature, "base64").toString().replace("0.3.0", "0.4.0");
  const forged = Buffer.from(text).toString("base64");
  expect(check({ signature: forged, version: "0.4.0" })).toThrow("comment is not signed");
});
