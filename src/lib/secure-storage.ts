import { gcm } from "@noble/ciphers/aes.js";
import { invoke } from "@tauri-apps/api/core";

// AES-GCM envelope used for sensitive localStorage values. The 256-bit key is
// created by the Rust side on first use and kept in the OS keychain; it is
// fetched once before the app mounts so all reads/writes are synchronous.
const PREFIX = "mydb:v1:";
const NONCE_BYTES = 12;

let key: Uint8Array | null = null;
let initPromise: Promise<void> | null = null;

function fromBase64(value: string): Uint8Array {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

/**
 * Fetches the at-rest encryption key from the Rust side. Call once before
 * mounting the app. If it fails, writes fail closed (see `secureSetItem`)
 * rather than silently downgrading sensitive values to plaintext.
 */
export function initSecureStorage(): Promise<void> {
  if (!initPromise) {
    initPromise = invoke<string>("local_storage_key")
      .then((value) => {
        const bytes = fromBase64(value);
        if (bytes.length === 32) key = bytes;
      })
      .catch(() => {
        key = null;
      });
  }
  return initPromise;
}

function encrypt(value: string): string | null {
  if (!key) return null;
  try {
    const nonce = crypto.getRandomValues(new Uint8Array(NONCE_BYTES));
    const ciphertext = gcm(key, nonce).encrypt(
      new TextEncoder().encode(value),
    );
    return `${PREFIX}${toBase64(nonce)}:${toBase64(ciphertext)}`;
  } catch {
    return null;
  }
}

function decrypt(raw: string): string | null {
  if (!key) return null;
  try {
    const body = raw.slice(PREFIX.length);
    const separator = body.indexOf(":");
    if (separator < 0) return null;
    const nonce = fromBase64(body.slice(0, separator));
    const ciphertext = fromBase64(body.slice(separator + 1));
    return new TextDecoder().decode(gcm(key, nonce).decrypt(ciphertext));
  } catch {
    return null;
  }
}

function readRaw(storageKey: string): string | null {
  try {
    return window.localStorage.getItem(storageKey);
  } catch {
    return null;
  }
}

function writeRaw(storageKey: string, value: string): boolean {
  try {
    window.localStorage.setItem(storageKey, value);
    return true;
  } catch {
    return false;
  }
}

/**
 * Reads and transparently decrypts a value. Plaintext values from older
 * versions are encrypted in place as soon as the key is available.
 */
export function secureGetItem(storageKey: string): string | null {
  const raw = readRaw(storageKey);
  if (raw === null) return null;
  if (!raw.startsWith(PREFIX)) {
    if (key) writeRaw(storageKey, encrypt(raw) ?? raw);
    return raw;
  }
  return decrypt(raw);
}

/**
 * Encrypts and stores a value. Returns false when the key is unavailable or
 * encryption fails: writing plaintext would silently downgrade the at-rest
 * protection documented in SECURITY.md. Existing ciphertext is left untouched
 * so a later launch can still read it.
 */
export function secureSetItem(storageKey: string, value: string): boolean {
  // Fail closed: without the key there is no safe way to persist the value.
  if (!key) return false;
  const raw = readRaw(storageKey);
  // A different key (for example after a keychain reset) cannot read the old
  // value. Keep one copy before overwriting so the data is not silently lost.
  if (raw !== null && raw.startsWith(PREFIX) && decrypt(raw) === null) {
    try {
      window.localStorage.setItem(`${storageKey}.undecryptable`, raw);
    } catch {
      // Best effort; storage may be full.
    }
  }
  const payload = encrypt(value);
  if (payload === null) return false;
  return writeRaw(storageKey, payload);
}

export function secureRemoveItem(storageKey: string): void {
  try {
    window.localStorage.removeItem(storageKey);
  } catch {
    // Storage unavailable; nothing to remove.
  }
}
