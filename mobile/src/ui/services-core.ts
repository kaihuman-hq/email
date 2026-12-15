// Well-known senders for the avatar: a compact port of server/src/web/templates/services.rs
// (name, logo slug, short glyph, brand bg / fg, registrable domains; subdomains match). Brands with a
// slug draw the Simple Icons mark (assets/logos, made by scripts/logos.mjs from web/src/logos); banks
// without one keep a brand-coloured monogram tile. Pure, node-tested.

export interface Brand { name: string; slug: string; glyph: string; bg: string; fg: string; domains: string[] }

const b = (name: string, slug: string, glyph: string, bg: string, fg: string, domains: string[]): Brand =>
  ({ name, slug, glyph, bg, fg, domains });

export const BRANDS: Brand[] = [
  b('Amazon', 'amazon', 'a', '#ff9900', '#111', ['amazon.com', 'amazon.de', 'amazon.co.uk', 'amazon.fr', 'amazon.it',
    'amazon.es', 'amazon.nl', 'amazon.at', 'amazon.ch', 'amazon.ca', 'aws.com', 'amazonpay.com', 'primevideo.com']),
  b('PayPal', 'paypal', 'P', '#003087', '#fff', ['paypal.com', 'paypal.de', 'paypal.at', 'paypal.ch', 'paypal.co.uk', 'paypalobjects.com']),
  b('Google', 'google', 'G', '#4285f4', '#fff', ['google.com', 'youtube.com', 'googlemail.com', 'g.co']),
  b('Apple', 'apple', 'A', '#1d1d1f', '#fff', ['apple.com', 'itunes.com']),
  b('Microsoft', 'microsoft', 'M', '#0078d4', '#fff', ['microsoft.com', 'office.com', 'microsoftonline.com', 'azure.com']),
  b('GitHub', 'github', 'gh', '#24292f', '#fff', ['github.com']),
  b('npm', 'npm', 'npm', '#cb3837', '#fff', ['npmjs.com']),
  // App only (desktop draws crates.io rows with the dev status icon): the Rust mark.
  b('crates.io', 'rust', 'rs', '#2d2a26', '#f4ede4', ['crates.io']),
  b('Netflix', 'netflix', 'N', '#e50914', '#fff', ['netflix.com']),
  b('Spotify', 'spotify', 'S', '#1db954', '#111', ['spotify.com']),
  b('Stripe', 'stripe', 'S', '#635bff', '#fff', ['stripe.com']),
  b('LinkedIn', 'linkedin', 'in', '#0a66c2', '#fff', ['linkedin.com']),
  b('Facebook', 'facebook', 'f', '#1877f2', '#fff', ['facebook.com', 'facebookmail.com', 'fb.com', 'meta.com']),
  b('eBay', 'ebay', 'e', '#e53238', '#fff', ['ebay.com', 'ebay.de', 'ebay.co.uk']),
  b('DHL', 'dhl', 'D', '#ffcc00', '#d40511', ['dhl.com', 'dhl.de']),
  b('UPS', 'ups', 'U', '#351c15', '#ffb500', ['ups.com']),
  b('FedEx', 'fedex', 'F', '#4d148c', '#fff', ['fedex.com']),
  b('Booking.com', 'bookingdotcom', 'B', '#003580', '#fff', ['booking.com']),
  b('Airbnb', 'airbnb', 'A', '#ff5a5f', '#fff', ['airbnb.com']),
  b('Uber', 'uber', 'U', '#000', '#fff', ['uber.com']),
  b('Slack', 'slack', 'S', '#4a154b', '#fff', ['slack.com']),
  b('Dropbox', 'dropbox', 'D', '#0061ff', '#fff', ['dropbox.com']),
  b('Cloudflare', 'cloudflare', 'C', '#f38020', '#111', ['cloudflare.com']),
  b('N26', 'n26', 'N', '#36a18b', '#fff', ['n26.com']),
  b('comdirect', '', 'c', '#ffd500', '#004b5a', ['comdirect.de']),
  b('Trade Republic', '', 'TR', '#111', '#fff', ['traderepublic.com']),
  b('BW-Bank', '', 'BW', '#e2001a', '#fff', ['bw-bank.de', 'lbbw.de']),
  b('ING', '', 'ING', '#ff6200', '#fff', ['ing.de', 'ing-diba.de', 'ing.com']),
  b('Consorsbank', '', 'C', '#0a8a3b', '#fff', ['consorsbank.de', 'cortalconsors.de', 'bnpparibas.de']),
];

const hostOf = (addr: string) => (addr.split('@').pop() ?? '').trim().toLowerCase().replace(/\.$/, '');
const inDomains = (host: string, ds: string[]) => ds.some((d) => host === d || host.endsWith('.' + d));

export function brandBySlug(slug: string | undefined): Brand | undefined {
  return slug ? BRANDS.find((x) => x.slug === slug) : undefined;
}

/** The brand a sender address belongs to; the server's slug wins when given. */
export function brandFor(addr: string, slug?: string): Brand | undefined {
  const bySlug = brandBySlug(slug);
  if (bySlug) return bySlug;
  const host = hostOf(addr);
  if (!host) return undefined;
  return BRANDS.find((x) => inDomains(host, x.domains));
}

/** One or two initials: first and last word of the name, else of the address' local part. */
export function initials(name: string, addr: string): string {
  const src = name.replace(/["'<>()]/g, '').trim() || (addr.split('@')[0] ?? '');
  const words = src.split(/[\s,._+-]+/).filter((w) => /\p{L}|\p{N}/u.test(w));
  if (!words.length) return '?';
  const first = (w: string) => (w.match(/[\p{L}\p{N}]/u)?.[0] ?? '').toUpperCase();
  return words.length === 1 ? first(words[0]) : first(words[0]) + first(words[words.length - 1]);
}

/** A stable hue (0-359) for an address. */
export function hueOf(addr: string): number {
  let h = 5381;
  for (const ch of addr.trim().toLowerCase()) h = ((h * 33) ^ ch.charCodeAt(0)) >>> 0;
  return h % 360;
}
