// Rules: Smart (ordered, switch per rule, editor sheet, Reorder mode) and Senders (allow / block).
import { useEffect, useState } from 'react';
import { FlatList, Pressable, RefreshControl, Switch, TextInput, View } from 'react-native';
import type { Rule, SenderRule } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { runOps } from '../src/actions/run';
import { queryClient } from '../src/data/cache';
import { invalidate, useRules, useSenderRules } from '../src/data/queries';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { a11yActions, move, sortRules } from '../src/rules/reorder-core';
import { RuleEditor } from '../src/rules/Editor';
import { decode, sentence } from '../src/rules/rule-text-core';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { Sheet, SheetItem } from '../src/ui/Sheet';
import { T } from '../src/ui/T';

type Tab = 'smart' | 'senders';
const TARGETS: ['needs-answer' | 'feed' | 'paper-trail', string][] = [['needs-answer', 'Needs answer'], ['feed', 'Feed'], ['paper-trail', 'Records']];
const targetName = (t?: string) => TARGETS.find(([k]) => k === t)?.[1] ?? t ?? '';

function Segment({ tab, onTab }: { tab: Tab; onTab: (t: Tab) => void }) {
  const { c } = useTheme();
  return (
    <View accessibilityRole="tablist" style={{ flexDirection: 'row', marginHorizontal: gutter, padding: 3, borderRadius: 14, backgroundColor: c.paper2 }}>
      {([['smart', 'Smart'], ['senders', 'Senders']] as [Tab, string][]).map(([k, l]) => (
        <Pressable key={k} onPress={() => onTab(k)} accessibilityRole="tab" accessibilityState={{ selected: tab === k }}
          style={{ flex: 1, minHeight: 44, borderRadius: 11, alignItems: 'center', justifyContent: 'center',
            backgroundColor: tab === k ? c.card : 'transparent' }}>
          <T v="ui" c={tab === k ? 'fg' : 'mut'}>{l}</T>
        </Pressable>
      ))}
    </View>
  );
}

function Smart({ top }: { top: React.ReactElement }) {
  const api = useApi();
  const { c } = useTheme();
  const rules = useRules();
  const [edit, setEdit] = useState<Rule | null>(null);
  const [reorder, setReorder] = useState(false);
  const list = sortRules(rules.data?.smart ?? []);

  const toggle = async (r: Rule, enabled: boolean) => {
    haptics.commit();
    type Rules = { smart: Rule[]; sender_total: number };
    const prev = queryClient.getQueryData<Rules>(['rules']);
    queryClient.setQueryData<Rules>(['rules'], (d) => d && { ...d, smart: d.smart.map((x) => (x.id === r.id ? { ...x, enabled } : x)) });
    try { await api.rules.state(r.id, { enabled }); } catch { haptics.warning(); queryClient.setQueryData(['rules'], prev); }
    invalidate('rules');
  };
  const shift = async (r: Rule, dir: -1 | 1) => {
    const m = move(list, r.id, dir);
    if (!m) return;
    haptics.commit();
    try { await api.rules.state(r.id, { position: m.position }); } catch { haptics.warning(); }
    invalidate('rules');
  };

  return (
    <>
      <FlatList
        data={list}
        keyExtractor={(r) => r.id}
        refreshControl={<RefreshControl refreshing={rules.isRefetching} onRefresh={() => void rules.refetch()} />}
        ListHeaderComponent={<>{top}{list.length ? (
          <View style={{ alignItems: 'flex-end', paddingHorizontal: gutter - 8 }}>
            <Pressable onPress={() => setReorder(!reorder)} accessibilityRole="button" style={{ minHeight: 44, paddingHorizontal: 8, justifyContent: 'center' }}>
              <T v="ui" c="accText">{reorder ? 'Done' : 'Reorder'}</T>
            </Pressable>
          </View>
        ) : null}</>}
        ListEmptyComponent={rules.isLoading ? undefined : <Empty title="No rules yet" lines={['Create a rule from an email, or on the web.']} />}
        ItemSeparatorComponent={() => <Hairline inset={gutter} right={gutter} />}
        renderItem={({ item, index }) => (
          <View style={{ flexDirection: 'row', alignItems: 'center', minHeight: 64, paddingHorizontal: gutter }}>
            <Pressable disabled={reorder} onPress={() => setEdit(item)} accessibilityRole="button" accessibilityLabel={`Edit ${item.name}`}
              accessibilityActions={a11yActions(index, list.length).map((a) => ({ name: a.name, label: a.label }))}
              onAccessibilityAction={(e) => { void shift(item, e.nativeEvent.actionName === 'moveUp' ? -1 : 1); }}
              style={{ flex: 1, paddingVertical: 10, gap: 2 }}>
              <T v="row1" weight="medium" numberOfLines={1}>{item.name}</T>
              <T v="meta" c="mut" numberOfLines={2}>{sentence(item.conditions.match, item.conditions.conditions.map(decode), item.actions)}</T>
            </Pressable>
            {reorder ? (
              <View style={{ flexDirection: 'row' }}>
                {([[-1, '↑', 'Move up'], [1, '↓', 'Move down']] as [-1 | 1, string, string][]).map(([d, g, l]) => {
                  const off = (d === -1 && index === 0) || (d === 1 && index === list.length - 1);
                  return (
                    <Pressable key={l} disabled={off} onPress={() => void shift(item, d)} accessibilityRole="button" accessibilityLabel={`${l}, ${item.name}`}
                      accessibilityState={{ disabled: off }} style={{ width: 44, height: 44, alignItems: 'center', justifyContent: 'center', opacity: off ? 0.3 : 1 }}>
                      <T v="headline" c="fg2">{g}</T>
                    </Pressable>
                  );
                })}
              </View>
            ) : (
              <Switch value={item.enabled} onValueChange={(v) => void toggle(item, v)} accessibilityRole="switch"
                accessibilityLabel={`${item.name} enabled`} trackColor={{ true: c.acc, false: c.line2 }} />
            )}
          </View>
        )}
      />
      <RuleEditor rule={edit} onClose={() => setEdit(null)} />
    </>
  );
}

function Senders({ top }: { top: React.ReactElement }) {
  const { c, t } = useTheme();
  const [q, setQ] = useState('');
  const [dq, setDq] = useState('');
  useEffect(() => { const h = setTimeout(() => setDq(q.trim()), 300); return () => clearTimeout(h); }, [q]);
  const res = useSenderRules(dq);
  const items: SenderRule[] = res.data?.pages.flatMap((p) => p.items) ?? [];
  const [sel, setSel] = useState<SenderRule | null>(null);

  const apply = async (s: SenderRule, decision: 'allow' | 'block', target?: 'needs-answer' | 'feed' | 'paper-trail') => {
    setSel(null);
    try {
      await runOps([{ op: 'screen', addr: s.addr, decision, ...(target ? { target } : {}) }],
        decision === 'block' ? 'Blocked' : 'Allowed', { quiet: true });
      haptics.success();
    } catch { /* runOps already warned */ }
    invalidate('sender-rules');
  };

  return (
    <>
      <FlatList
        data={items}
        keyboardShouldPersistTaps="handled"
        ListHeaderComponent={<>{top}
      <View style={{ paddingHorizontal: gutter, paddingTop: 10 }}>
        <TextInput value={q} onChangeText={setQ} placeholder="Search senders" placeholderTextColor={c.mut} accessibilityLabel="Search senders"
          autoCapitalize="none" autoCorrect={false} clearButtonMode="while-editing"
          style={[t.row1, { minHeight: 44, borderRadius: 12, borderWidth: 1, borderColor: c.line2, paddingHorizontal: 12, color: c.fg }]} />
      </View>
        </>}
        keyExtractor={(s) => s.addr}
        refreshControl={<RefreshControl refreshing={res.isRefetching && !res.isFetchingNextPage} onRefresh={() => void res.refetch()} />}
        onEndReached={() => { if (res.hasNextPage && !res.isFetchingNextPage) void res.fetchNextPage(); }}
        ListEmptyComponent={res.isLoading ? undefined : <Empty title="No senders" lines={dq ? ['Nothing matches that search.'] : ['Decide on a sender in the Screener.']} />}
        ItemSeparatorComponent={() => <Hairline inset={gutter} right={gutter} />}
        renderItem={({ item }) => (
          <Pressable onPress={() => setSel(item)} accessibilityRole="button"
            accessibilityLabel={`${item.addr}, ${item.decision === 'block' ? 'blocked' : `allowed to ${targetName(item.target)}`}, ${item.n} mails`}
            style={({ pressed }) => ({ minHeight: 64, paddingHorizontal: gutter, paddingVertical: 10, justifyContent: 'center', gap: 2, backgroundColor: pressed ? c.line : 'transparent' })}>
            <T v="row1" weight="medium" numberOfLines={1}>{item.addr}</T>
            <T v="meta" c={item.decision === 'block' ? 'bad' : 'mut'}>
              {item.decision === 'block' ? 'Blocked' : `Allowed → ${targetName(item.target)}`} · {item.n} {item.n === 1 ? 'mail' : 'mails'}
            </T>
          </Pressable>
        )}
      />
      <Sheet visible={!!sel} onClose={() => setSel(null)} title={sel?.addr}>
        {sel ? (
          <View>
            {TARGETS.map(([k, l]) => (
              <SheetItem key={k} label={`Allow → ${l}`} selected={sel.decision === 'allow' && sel.target === k} onPress={() => void apply(sel, 'allow', k)} />
            ))}
            <SheetItem label="Block" danger selected={sel.decision === 'block'} onPress={() => void apply(sel, 'block')} />
          </View>
        ) : null}
      </Sheet>
    </>
  );
}

export default function Rules() {
  const { c } = useTheme();
  const [tab, setTab] = useState<Tab>('smart');
  const top = <><ScreenTitle title="Rules" /><Segment tab={tab} onTab={setTab} /></>;
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} />
      {tab === 'smart' ? <Smart top={top} /> : <Senders top={top} />}
    </View>
  );
}
