// Query hooks over the active Api, one persisted cache (7 days, per mode).
import { useEffect, useMemo, type ReactNode } from 'react';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { PersistQueryClientProvider } from '@tanstack/react-query-persist-client';
import type { ActionsOut, Home, ListPage, View } from '../api/types';
import { useApi, useMode } from '../api/client';
import { MAX_AGE, persisterFor, queryClient } from './cache';
import { cacheKey } from './session';
import { onActions } from '../actions/run';

const tzo = () => new Date().getTimezoneOffset();

export function DataProvider({ children }: { children: ReactNode }) {
  const mode = useMode();
  const key = cacheKey(mode);
  const persister = useMemo(() => persisterFor(key), [key]);
  return (
    <PersistQueryClientProvider key={key} client={queryClient} persistOptions={{ persister, maxAge: MAX_AGE, buster: 'v1' }}>
      {children}
    </PersistQueryClientProvider>
  );
}

export function useHome() {
  const api = useApi();
  return useQuery({ queryKey: ['home'], queryFn: () => api.home(tzo()) });
}

export function useList(view: View, stack?: string) {
  const api = useApi();
  return useInfiniteQuery({
    queryKey: ['list', view, stack ?? null],
    initialPageParam: undefined as { after: string; asof: string } | undefined,
    queryFn: ({ pageParam }): Promise<ListPage> => api.list(view, { after: pageParam?.after, asof: pageParam?.asof, stack }),
    getNextPageParam: (p: ListPage) => (p.next ? { after: p.next, asof: p.asof } : undefined),
  });
}

export function useThread(id: string) {
  const api = useApi();
  return useQuery({ queryKey: ['thread', id], queryFn: () => api.thread(id) });
}

export function useScreener() {
  const api = useApi();
  return useQuery({ queryKey: ['screener'], queryFn: () => api.screener() });
}

export function useIdentities() {
  const api = useApi();
  return useQuery({ queryKey: ['identities'], queryFn: () => api.identities(), staleTime: 10 * 60_000 });
}

export function useMeta() {
  const api = useApi();
  return useQuery({ queryKey: ['meta'], queryFn: () => api.meta(), staleTime: 10 * 60_000 });
}

/** After 1 s on screen an unread thread is marked read. */
export function useMarkRead(id: string | undefined, unread: boolean): void {
  const api = useApi();
  useEffect(() => {
    if (!id || !unread) return;
    const t = setTimeout(() => {
      // Bypasses runOps on purpose: marking read is silent (no undo pill, no haptics).
      api.actions([{ op: 'read', ids: [id] }]).then((out) => {
        refreshAfterActions(out);
        queryClient.invalidateQueries({ queryKey: ['thread', id] });
      }).catch(() => {});
    }, 1000);
    return () => clearTimeout(t);
  }, [api, id, unread]);
}

/** Live events: any event refetches home and lists; `resync` also threads. */
export function useLive(): void {
  const api = useApi();
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let resync = false;
    const stop = api.events((e) => {
      if (e.type === 'resync') resync = true;
      if (timer) return;
      timer = setTimeout(() => {
        timer = undefined;
        queryClient.invalidateQueries({ queryKey: ['home'] });
        queryClient.invalidateQueries({ queryKey: ['list'] });
        queryClient.invalidateQueries({ queryKey: ['screener'] });
        if (resync) queryClient.invalidateQueries({ queryKey: ['thread'] });
        resync = false;
      }, 300);
    });
    // Undo / failure restores from runOps: the rows come back through a refetch.
    const offActions = onActions((e) => {
      if (e.type === 'changed' && e.out) refreshAfterActions(e.out);
      else if (e.type !== 'hide') {
        queryClient.invalidateQueries({ queryKey: ['list'] });
        queryClient.invalidateQueries({ queryKey: ['home'] });
        queryClient.invalidateQueries({ queryKey: ['screener'] });
      }
    });
    return () => { stop(); offActions(); if (timer) clearTimeout(timer); };
  }, [api]);
}

/** Write the server's fresh numbers into the cached Home, then refetch the lists. */
export function refreshAfterActions(out: ActionsOut): void {
  queryClient.setQueryData<Home>(['home'], (h) => (h ? { ...h, counts: out.counts, open: out.open, needs_you: out.needs_you } : h));
  queryClient.invalidateQueries({ queryKey: ['list'] });
  queryClient.invalidateQueries({ queryKey: ['home'] });
  queryClient.invalidateQueries({ queryKey: ['screener'] });
}
