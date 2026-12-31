import { Buffer } from "node:buffer";
import { createHash, createPrivateKey, createPublicKey, sign, verify, type KeyObject } from "node:crypto";

const PRIVATE_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
const PUBLIC_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

export const sha256Hex = (data: string | Uint8Array): string => createHash("sha256").update(data).digest("hex");
/** Short name of a key, for people to compare. The app computes the same. */
export const keyId = (publicKey: Uint8Array): string => sha256Hex(publicKey).slice(0, 16);

export class ServerKey {
  readonly #key: KeyObject;
  readonly publicKey: Buffer;
  constructor(seed: Uint8Array) {
    if (seed.length !== 32) throw new Error("the service key must be 32 bytes");
    this.#key = createPrivateKey({ key: Buffer.concat([PRIVATE_PREFIX, seed]), format: "der", type: "pkcs8" });
    this.publicKey = createPublicKey(this.#key).export({ format: "der", type: "spki" }).subarray(PUBLIC_PREFIX.length);
  }
  sign(text: string): string {
    return sign(null, Buffer.from(text), this.#key).toString("hex");
  }
}

export function isSignedBy(publicKey: Uint8Array, text: string, signature: string): boolean {
  if (publicKey.length !== 32 || !/^[0-9a-f]{128}$/.test(signature)) return false;
  try {
    const key = createPublicKey({ key: Buffer.concat([PUBLIC_PREFIX, publicKey]), format: "der", type: "spki" });
    return verify(null, Buffer.from(text), key, Buffer.from(signature, "hex"));
  } catch {
    return false;
  }
}

export const requestText = (method: string, path: string, time: string, nonce: string, body: Uint8Array): string =>
  `BM-REQUEST-1\n${method}\n${path}\n${time}\n${nonce}\n${sha256Hex(body)}`;
export const replyText = (nonce: string, status: number, body: Uint8Array): string =>
  `BM-REPLY-1\n${nonce}\n${status}\n${sha256Hex(body)}`;
