// Cloudflare Pages Function: proxy to the backend, streaming (no buffering), cookies passed through.
import { backendHeaders, buildTarget } from '../src/proxy-core';

interface Env { BACKEND_URL: string; PROXY_SECRET?: string }
type Ctx = { request: Request; env: Env };

export const onRequest = async ({ request, env }: Ctx): Promise<Response> => {
  const target = buildTarget(request.url, env.BACKEND_URL);
  if (!target) return new Response('bad request', { status: 400 });
  const init: RequestInit = {
    method: request.method,
    headers: await backendHeaders(request.headers, target, request.method, env.PROXY_SECRET),
    body: request.method === 'GET' || request.method === 'HEAD' ? undefined : request.body,
    redirect: 'manual',
  };
  return fetch(new Request(target, init));
};
