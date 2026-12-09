// Pure helpers of the compose attachments island (islands/attachments.ts). Sizes use
// 1 MB = 2^20 bytes, like the server (`ProviderConfig::max_attachment_bytes`).
export interface Att { id: string; name: string; size: number; type: string }

const MB = 1024 * 1024;

/** "812 B", "2 KB", "1.5 MB" (same rounding as the server's `human_size`). */
export function fmtSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < MB) return `${Math.round(n / 1024)} KB`;
  return `${(n / MB).toFixed(1)} MB`;
}

/** "26 MB" / "25.1 MB": rounded up to a tenth, so a total over the limit never reads as equal. */
export function fmtMb(n: number): string {
  const t = Math.ceil((n * 10) / MB);
  return t % 10 === 0 ? `${t / 10} MB` : `${Math.floor(t / 10)}.${t % 10} MB`;
}

export function total(files: Pick<Att, 'size'>[], extra = 0): number {
  return files.reduce((s, f) => s + f.size, extra);
}

/** True when `bytes` does not fit the provider's limit (`limit` 0 = unknown, never refuse). */
export function over(bytes: number, limit: number): boolean {
  return limit > 0 && bytes > limit;
}

/** "Attachments are 26 MB; Resend accepts up to 25 MB." */
export function limitMessage(bytes: number, limit: number, provider: string): string {
  return `Attachments are ${fmtMb(bytes)}; ${provider || 'this sender'} accepts up to ${fmtMb(limit)}.`;
}

/** Value of the hidden `atts` field. */
export function idsValue(files: Pick<Att, 'id'>[]): string {
  return files.map((f) => f.id).join(',');
}

/** Value of the hidden `fwd_drop` field: sorted indices. */
export function dropValue(dropped: Iterable<number>): string {
  return [...new Set(dropped)].sort((a, b) => a - b).join(',');
}

/** `/uploads?name=…` with the name percent-encoded. */
export function uploadUrl(name: string): string {
  return `/uploads?name=${encodeURIComponent(name)}`;
}

/** Icon kind per file (mirrors `attachment_templates::icon_kind`). */
export function iconKind(name: string, type: string): string {
  const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '';
  const t = type.toLowerCase();
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'avif', 'heic', 'svg', 'tif', 'tiff'].includes(ext)) return 'image';
  if (ext === 'pdf') return 'pdf';
  if (['zip', 'gz', 'tgz', 'tar', '7z', 'rar', 'bz2', 'xz'].includes(ext)) return 'archive';
  if (['xls', 'xlsx', 'ods', 'csv', 'numbers'].includes(ext)) return 'sheet';
  if (['doc', 'docx', 'odt', 'rtf', 'txt', 'md', 'ppt', 'pptx', 'odp', 'pages'].includes(ext)) return 'doc';
  if (t.startsWith('image/')) return 'image';
  if (t === 'application/pdf') return 'pdf';
  if (t.includes('zip')) return 'archive';
  if (t.includes('spreadsheet') || t.includes('excel')) return 'sheet';
  if (t.includes('word') || t.startsWith('text/')) return 'doc';
  return 'file';
}

/** The file list a form reports in `input[name=atts]` `data-meta` (bad or missing = none). */
export function parseMeta(raw: string | undefined): Att[] {
  try {
    const v: unknown = JSON.parse(raw ?? '[]');
    return Array.isArray(v) ? (v as Att[]) : [];
  } catch {
    return [];
  }
}

/** Files of sends that can still be undone, by outbox id (the form clears its chips on success). */
export class SentFiles {
  private m = new Map<string, Att[]>();
  remember(id: string, files: Att[]): void {
    if (files.length) this.m.set(id, files);
  }
  take(id: string): Att[] {
    const f = this.m.get(id) ?? [];
    this.m.delete(id);
    return f;
  }
  forget(id: string): void {
    this.m.delete(id);
  }
}
