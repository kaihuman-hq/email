// Pure WebAuthn wire helpers for `auth.ts`: the server speaks b64url (no padding) for every
// binary field; the browser API wants ArrayBuffers.

export function b64urlToBytes(s: string): Uint8Array<ArrayBuffer> {
  const b64 = s.replace(/-/g, '+').replace(/_/g, '/');
  const bin = atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4));
  const out = new Uint8Array(new ArrayBuffer(bin.length));
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function bytesToB64url(buf: ArrayBuffer | ArrayBufferView): string {
  const b = buf instanceof ArrayBuffer ? new Uint8Array(buf) : new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  let bin = '';
  for (const x of b) bin += String.fromCharCode(x);
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

type Desc = { type: string; id: string };
type Json = Record<string, unknown>;

const descs = (l: unknown) =>
  ((l as Desc[] | undefined) ?? []).map((d) => ({ type: 'public-key' as const, id: b64urlToBytes(d.id) }));

/** Server register/start JSON -> `PublicKeyCredentialCreationOptions`. */
export function creationOptions(o: Json): PublicKeyCredentialCreationOptions {
  const user = o.user as { id: string; name: string; displayName: string };
  return {
    ...(o as object),
    challenge: b64urlToBytes(o.challenge as string),
    user: { ...user, id: b64urlToBytes(user.id) },
    excludeCredentials: descs(o.excludeCredentials),
  } as unknown as PublicKeyCredentialCreationOptions;
}

/** Server login|stepup/start JSON -> `PublicKeyCredentialRequestOptions`. */
export function requestOptions(o: Json): PublicKeyCredentialRequestOptions {
  return {
    ...(o as object),
    challenge: b64urlToBytes(o.challenge as string),
    allowCredentials: descs(o.allowCredentials),
  } as unknown as PublicKeyCredentialRequestOptions;
}

type Cred = { id: string; rawId: ArrayBuffer; type: string; response: Record<string, ArrayBuffer | null | unknown> };

const enc = (v: unknown) => (v instanceof ArrayBuffer || ArrayBuffer.isView(v) ? bytesToB64url(v as ArrayBuffer) : null);

/** A created credential -> register/finish JSON. */
export function attestationJson(c: Cred, name?: string): Json {
  return {
    id: c.id,
    rawId: bytesToB64url(c.rawId),
    type: c.type,
    name: name ?? null,
    response: {
      clientDataJSON: enc(c.response.clientDataJSON),
      attestationObject: enc(c.response.attestationObject),
    },
  };
}

/** An assertion -> login|stepup/finish JSON. */
export function assertionJson(c: Cred): Json {
  return {
    id: c.id,
    rawId: bytesToB64url(c.rawId),
    type: c.type,
    response: {
      clientDataJSON: enc(c.response.clientDataJSON),
      authenticatorData: enc(c.response.authenticatorData),
      signature: enc(c.response.signature),
      userHandle: enc(c.response.userHandle),
    },
  };
}

/** Whole seconds until `expires` (unix seconds) at `now` (unix seconds, may be fractional); >= 0. */
export function remaining(expires: number, now: number): number {
  const left = Math.floor(expires - now);
  return Number.isFinite(left) && left > 0 ? left : 0;
}

/** `mm:ss` of a second count (negative = 0). */
export function mmss(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(Math.floor(s / 60))}:${pad(s % 60)}`;
}
