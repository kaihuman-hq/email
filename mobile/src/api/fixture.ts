// Fixture back end ("Try the demo"): the bundled snapshot of the mock server, ops applied in memory.
import type { Api, Config, ListPage, Home, ThreadDoc, Sender, SearchOut, Identity, View } from './types';
import home from '../../fixtures/home.json';
import needsAnswer from '../../fixtures/list-needs-answer.json';
import feed from '../../fixtures/list-feed.json';
import done from '../../fixtures/list-done.json';
import screener from '../../fixtures/screener.json';
import thread1 from '../../fixtures/thread-1.json';
import threadHtml from '../../fixtures/thread-html.json';
import search from '../../fixtures/search.json';
import identities from '../../fixtures/identities.json';
import threadInvite from '../../fixtures/thread-invite.json';
import config from '../../fixtures/config.json';
import { createStore, type FixtureData } from './fixture-core.ts';
import { demoHidden, demoSent } from './fixture-triage-core.ts';

export function fixtureData(): FixtureData {
  const clone = <T,>(v: unknown) => JSON.parse(JSON.stringify(v)) as T;
  return {
    home: clone<Home>(home),
    lists: {
      'needs-answer': clone<ListPage>(needsAnswer),
      feed: clone<ListPage>(feed),
      done: clone<ListPage>(done),
    } as Partial<Record<View, ListPage>>,
    threads: [clone<ThreadDoc>(thread1), clone<ThreadDoc>(threadHtml), clone<ThreadDoc>(threadInvite)],
    screener: clone<{ senders: Sender[] }>(screener),
    search: clone<SearchOut>(search),
    identities: clone<{ identities: Identity[] }>(identities),
    config: clone<Config>(config),
    hidden: demoHidden(Math.floor(Date.now() / 1000)),
    sent: demoSent(Math.floor(Date.now() / 1000)),
  };
}

export function fixtureApi(): Api {
  return createStore(fixtureData()).api;
}
