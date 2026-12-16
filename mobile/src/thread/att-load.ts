// Fetch one attachment for the in-app viewer, with the Bearer header on a real server (a plain URL in a
// new tab or <img> would carry no token). Web: a typed blob URL (+ its text for text files); native: a
// file in the cache (+ its text). The demo has no files: `demo` tells the viewer to say so.
import { Platform } from 'react-native';
import { Directory, File, Paths } from 'expo-file-system';
import { safeName } from './att-core.ts';

export interface Loaded { uri: string; text?: string; demo?: boolean }

export async function loadAtt(url: string, token: string | undefined, type: string, name: string, wantText: boolean): Promise<Loaded> {
  if (url.startsWith('about:')) return { uri: '', demo: true };
  const headers = token ? { Authorization: `Bearer ${token}` } : undefined;
  if (Platform.OS === 'web') {
    const r = await fetch(url, { headers });
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    const buf = await r.arrayBuffer();
    const blob = new Blob([buf], { type: type || 'application/octet-stream' });
    return { uri: URL.createObjectURL(blob), text: wantText ? new TextDecoder().decode(buf) : undefined };
  }
  const dir = new Directory(Paths.cache, 'att');
  dir.create({ intermediates: true, idempotent: true });
  const file = await File.downloadFileAsync(url, new File(dir, safeName(name)), { headers, idempotent: true });
  return { uri: file.uri, text: wantText ? await file.text() : undefined };
}
