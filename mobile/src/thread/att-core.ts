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
