// Instant intro (v15, after Superhuman): move the person who made the introduction to Bcc
// and thank them. Pure; tested in intro-core.test.ts.

export interface Fields { to: string; cc: string; bcc: string; body: string }

/** First word of the name, else the local part (mirrors `reply_templates::first_name`). */
export const firstName = (name: string, addr: string): string =>
  name.trim().split(/\s+/)[0] || addr.split('@')[0] || addr;

const split = (s: string): string[] => s.split(',').map((x) => x.trim()).filter(Boolean);
const addrOf = (r: string): string => (/<([^>]+)>/.exec(r)?.[1] ?? r).trim().toLowerCase();

export function intro(f: Fields, addr: string, name: string): Fields {
  const a = addr.trim().toLowerCase();
  const keep = (s: string) => split(s).filter((r) => addrOf(r) !== a);
  let to = keep(f.to);
  let cc = keep(f.cc);
  if (!to.length) { to = cc; cc = []; }
  const bcc = split(f.bcc);
  if (!bcc.some((r) => addrOf(r) === a)) bcc.push(addr.trim());
  const thanks = `Thanks ${firstName(name, addr)} (moved to Bcc)!`;
  const body = f.body.startsWith(thanks) ? f.body : `${thanks}\n\n${f.body.replace(/^\n+/, '')}`;
  return { to: to.join(', '), cc: cc.join(', '), bcc: bcc.join(', '), body };
}
