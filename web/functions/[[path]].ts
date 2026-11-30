// Cloudflare Pages Function: proxy to the backend, streaming (no buffering), cookies passed through.
interface Env { BACKEND_URL: string }
type Ctx = { request: Request; env: Env };

export const onRequest = async ({ request, env }: Ctx): Promise<Response> => {
  const url = new URL(request.url);
  const target = new URL(url.pathname + url.search, env.BACKEND_URL);
  const init: RequestInit = {
    method: request.method,
    headers: request.headers,
    body: request.method === 'GET' || request.method === 'HEAD' ? undefined : request.body,
    redirect: 'manual',
  };
  return fetch(new Request(target, init));
};
