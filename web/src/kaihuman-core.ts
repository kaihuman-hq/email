// "Todo in kaihuman": the prefill link (docs/kaihuman-integration.md, "Todo link"). Pure.
// {app_url}/quick-todo#text=<subject>&url=<thread url>; data in the fragment, never the query.

export const DEFAULT_APP_URL = 'https://app.kaihuman.com';
const TEXT_MAX = 500;

export function todoLink(appUrl: string, subject: string, threadUrl: string): string {
  const base = (appUrl.trim() || DEFAULT_APP_URL).replace(/\/+$/, '');
  const text = subject.replace(/\s+/g, ' ').trim().slice(0, TEXT_MAX);
  const parts: string[] = [];
  if (text) parts.push(`text=${encodeURIComponent(text)}`);
  if (/^https?:\/\//i.test(threadUrl)) parts.push(`url=${encodeURIComponent(threadUrl)}`);
  return `${base}/quick-todo${parts.length ? `#${parts.join('&')}` : ''}`;
}
