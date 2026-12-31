// Checks a signature as the installed apps do, so that a wrong key stops the release.
import { createHash, createPublicKey, verify } from "node:crypto";

/** What comes before the 32 bytes of an Ed25519 key in its usual format. */
const KEY_START = Buffer.from("302a300506032b6570032100", "hex");
const COMMENT = "trusted comment: ";

const linesOf = (base64) => Buffer.from(base64, "base64").toString("utf8").split(/\r?\n/);

/** `signature` is the text of a `.sig` file, and `pubkey` the one in `tauri.conf.json`. It throws if
 * the apps would refuse the file. */
export function checkSignature({ file, signature, pubkey, version }) {
  // Both have two letters for the algorithm, eight bytes with the name of the key, and the rest
  const key = Buffer.from(linesOf(pubkey)[1], "base64");
  const [, line, comment, last] = linesOf(signature);
  const signed = Buffer.from(line, "base64");
  if (!signed.subarray(2, 10).equals(key.subarray(2, 10))) {
    throw new Error("the signature is from another key");
  }
  const publicKey = createPublicKey({
    key: Buffer.concat([KEY_START, key.subarray(10)]),
    format: "der",
    type: "spki",
  });
  const isGood = (data, bytes) => verify(null, data, publicKey, bytes);
  const hash = createHash("blake2b512").update(file).digest();
  if (!isGood(hash, signed.subarray(10))) throw new Error("the signature is from another file");
  if (!comment.startsWith(COMMENT)) throw new Error("the signature has no comment");
  const text = comment.slice(COMMENT.length);
  const both = Buffer.concat([signed.subarray(10), Buffer.from(text)]);
  if (!isGood(both, Buffer.from(last, "base64"))) throw new Error("the comment is not signed");
  if (!text.split("\t").includes(`version:${version}`)) {
    throw new Error(`the signature is not for version ${version}`);
  }
}
