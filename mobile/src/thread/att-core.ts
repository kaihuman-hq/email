// Attachment chips (pure): size text, a kind word, preview vs share, the spoken label, a safe file name.
import type { Att } from '../api/types.ts';

export function sizeText(n?: number): string {
  if (!n) return '';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

const ext = (name: string) => (/\.([a-z0-9]+)$/i.exec(name)?.[1] ?? '').toLowerCase();
const EXT: Record<string, string> = {
  pdf: 'PDF', doc: 'Word', docx: 'Word', pages: 'Document', xls: 'Spreadsheet', xlsx: 'Spreadsheet', csv: 'Spreadsheet',
  numbers: 'Spreadsheet', ppt: 'Slides', pptx: 'Slides', key: 'Slides', txt: 'Text', md: 'Text', ics: 'Calendar',
  zip: 'Archive', gz: 'Archive', jpg: 'Image', jpeg: 'Image', png: 'Image', gif: 'Image', heic: 'Image', webp: 'Image',
};

export function kindOf(type: string, name: string): string {
  const t = type.toLowerCase();
  if (t === 'application/pdf') return 'PDF';
  if (t.startsWith('image/')) return 'Image';
  if (t === 'text/calendar') return 'Calendar';
  if (t.includes('zip') || t.includes('compressed')) return 'Archive';
  return EXT[ext(name)] ?? (t.startsWith('text/') ? 'Text' : 'File');
}

/** QuickLook (iOS share sheet preview) handles these; HTML / archives / unknown go straight to Share. */
export function openMode(type: string, name: string): 'preview' | 'share' {
  if (type.toLowerCase() === 'text/html' || ext(name) === 'html' || ext(name) === 'htm') return 'share';
  const k = kindOf(type, name);
  return ['PDF', 'Image', 'Text', 'Word', 'Spreadsheet', 'Slides', 'Document', 'Calendar'].includes(k) ? 'preview' : 'share';
}

export function attLabel(a: Att): string {
  const parts = [a.name, kindOf(a.type, a.name)];
  const s = sizeText(a.size);
  if (s) parts.push(s);
  parts.push(openMode(a.type, a.name) === 'preview' ? 'opens preview' : 'opens share sheet');
  return parts.join(', ');
}

/** Last path part, control and reserved characters replaced, no leading dots. */
export function safeName(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? '';
  // eslint-disable-next-line no-control-regex
  const s = base.replace(/[\u0000-\u001f\u007f:*?"<>|]/g, '_').replace(/^\.+/, '').trim();
  return s || 'attachment';
}

const IMG = ['png', 'jpg', 'jpeg', 'gif', 'webp'];
const TEXT = ['txt', 'md', 'markdown', 'csv', 'json', 'log', 'ics', 'xml', 'yml', 'yaml', 'toml'];

/** What the in-app viewer shows: images, PDFs and plain text open in the app; the rest (HTML, archives,
 * office files, HEIC) goes to the share sheet / a download. */
export function viewerKind(type: string, name: string): 'image' | 'pdf' | 'text' | 'other' {
  const t = type.toLowerCase();
  const e = ext(name);
  if (t === 'text/html' || e === 'html' || e === 'htm') return 'other';
  if (t === 'application/pdf' || e === 'pdf') return 'pdf';
  if (IMG.includes(e) || ['image/png', 'image/jpeg', 'image/gif', 'image/webp'].includes(t)) return 'image';
  if (TEXT.includes(e) || t.startsWith('text/') || t === 'application/json') return 'text';
  return 'other';
}

export function isMarkdown(type: string, name: string): boolean {
  return type.toLowerCase() === 'text/markdown' || ['md', 'markdown'].includes(ext(name));
}

export interface MdLine { k: 'h' | 'li' | 'quote' | 'code' | 'p' | 'gap'; text: string; level?: number }

/** A small Markdown reading view: one block per line (headings, bullets, quotes, fenced code, text with
 * `**` / `__` / backticks dropped). Not a full parser: enough to read notes and READMEs. */
export function mdLines(src: string): MdLine[] {
  const out: MdLine[] = [];
  let code = false;
  for (const raw of src.replace(/\r\n?/g, '\n').split('\n')) {
    if (/^\s*```/.test(raw)) { code = !code; continue; }
    if (code) { out.push({ k: 'code', text: raw }); continue; }
    const line = raw.trimEnd();
    const plain = (s: string) => s.replace(/\*\*|__|`/g, '');
    let m: RegExpExecArray | null;
    if (!line.trim()) { if (out.length && out[out.length - 1].k !== 'gap') out.push({ k: 'gap', text: '' }); }
    else if ((m = /^(#{1,6})\s+(.*)$/.exec(line))) out.push({ k: 'h', text: plain(m[2]), level: m[1].length });
    else if ((m = /^\s*[-*+]\s+(.*)$/.exec(line))) out.push({ k: 'li', text: plain(m[1]) });
    else if ((m = /^>\s?(.*)$/.exec(line))) out.push({ k: 'quote', text: plain(m[1]) });
    else out.push({ k: 'p', text: plain(line) });
  }
  return out;
}
