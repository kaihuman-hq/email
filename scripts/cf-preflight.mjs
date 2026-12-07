// Checks the Cloudflare credentials before `wrangler pages deploy`, which hides the cause of a
// failed request behind a bare "fetch failed". Prints only shapes, error codes and HTTP statuses,
// never a secret. Usage: node scripts/cf-preflight.mjs <pages-project>
const project = process.argv[2];
const token = process.env.CLOUDFLARE_API_TOKEN ?? "";
const account = process.env.CLOUDFLARE_ACCOUNT_ID ?? "";
const fail = (msg) => {
  console.error(`::error::${msg}`);
  process.exit(1);
};

if (!project) fail("usage: node scripts/cf-preflight.mjs <pages-project>");
if (!token) fail("CLOUDFLARE_API_TOKEN is empty: set it in the 'production' environment (or repo secrets)");
if (!/^[A-Za-z0-9._-]+$/.test(token))
  fail(`CLOUDFLARE_API_TOKEN (length ${token.length}) has characters outside [A-Za-z0-9._-]: whitespace or a paste artefact; set it again`);
if (!/^[0-9a-f]{32}$/.test(account))
  fail(`CLOUDFLARE_ACCOUNT_ID (length ${account.length}) is not 32 hex characters; set it again`);

const url = `https://api.cloudflare.com/client/v4/accounts/${account}/pages/projects/${project}`;
let res;
try {
  res = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
} catch (e) {
  const c = e.cause ?? {};
  fail(`Cloudflare API unreachable: ${e.message}; cause: ${c.code ?? ""} ${c.message ?? String(c)}`.trim());
}
if (!res.ok) {
  const body = await res.json().catch(() => ({}));
  const errors = (body.errors ?? []).map((x) => `${x.code} ${x.message}`).join("; ");
  fail(`Cloudflare API: HTTP ${res.status} for Pages project '${project}': ${errors || "no details"}`);
}
console.log(`Cloudflare credentials ok for Pages project '${project}'`);
