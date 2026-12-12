// Server address input -> base URL. No scheme: https, except localhost / 127.0.0.1 (http). Plain http only there.
const LOCAL = /^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i;

export function normalizeBase(input: string): string {
  let s = input.trim();
  if (!s) throw new Error('Enter the server address');
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(s)) s = (LOCAL.test(s) ? 'http://' : 'https://') + s;
  s = s.replace(/\/+$/, '');
  const m = /^(https?):\/\/(.*)$/i.exec(s);
  if (!m) throw new Error('Use an http(s) address');
  if (m[1].toLowerCase() === 'http' && !LOCAL.test(m[2])) throw new Error('This server must use https');
  return s;
}
