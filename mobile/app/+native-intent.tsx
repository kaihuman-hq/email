// System URLs into the app (native only). `kmail://pair?s=&c=` -> `/connect?s=&c=`; the rest passes.
// The URL carries a pairing code: never log it.
import { redirectPath } from '../src/native/intent-core';

export function redirectSystemPath({ path }: { path: string; initial: boolean }): string {
  try {
    return redirectPath(path);
  } catch {
    return path;
  }
}
