// Learned rule suggestions (zero plan F2) on top of the Rules screen: "You deleted 5 from Stripe,
// 4 unopened. Always delete?" with the offered actions and Not now. Absent when there are none.
import { useState } from 'react';
import { Pressable, View } from 'react-native';
import type { RuleSuggestion, SuggestAction } from '../api/types';
import { useApi } from '../api/client';
import { haptics } from '../actions/haptics';
import { showPill } from '../actions/pill';
import { ERROR_MS, acceptedText, suggestLabel } from '../actions/pill-core';
import { invalidate, useSuggestions } from '../data/queries';
import { brand, gutter, useTheme } from '../theme';
import { Card } from '../ui/Card';
import { T } from '../ui/T';

export function SuggestionsHead() {
  const q = useSuggestions();
  const items = q.data?.items ?? [];
  if (!items.length) return null;
  return (
    <View testID="rule-suggestions" style={{ paddingHorizontal: 14, paddingBottom: 12 }}>
      <Card title="Suggested rules" aside={String(items.length)}>
        {items.map((s, i) => <Item key={s.key} s={s} first={i === 0} />)}
      </Card>
    </View>
  );
}

function Item({ s, first }: { s: RuleSuggestion; first: boolean }) {
  const api = useApi();
  const { c } = useTheme();
  const [busy, setBusy] = useState(false);
  const accept = async (a: SuggestAction) => {
    setBusy(true);
    try {
      const r = await api.suggestionAccept({ key: s.key, action: a.id, ...(a.days ? { days: a.days } : {}), ...(a.to ? { to: a.to } : {}), apply: true });
      haptics.success();
      showPill({ kind: 'info', text: acceptedText(r.applied) });
    } catch {
      haptics.warning();
      showPill({ kind: 'error', text: "Couldn't save the rule", ms: ERROR_MS });
    }
    setBusy(false);
    invalidate('suggestions', 'rules', 'list', 'home');
  };
  const dismiss = async () => {
    setBusy(true);
    await api.suggestionDismiss(s.key).catch(() => {});
    invalidate('suggestions');
  };
  const chip = (label: string, onPress: () => void, lime: boolean, a11y: string) => (
    <Pressable key={label} disabled={busy} onPress={onPress} accessibilityRole="button" accessibilityLabel={a11y}
      style={({ pressed }) => ({ minHeight: 40, paddingHorizontal: 16, borderRadius: 999, justifyContent: 'center',
        backgroundColor: lime ? brand.lime : 'transparent', borderWidth: lime ? 0 : 1, borderColor: c.line2, opacity: busy ? 0.5 : pressed ? 0.7 : 1 })}>
      <T v="ui" weight="semi" style={{ color: lime ? brand.ink : c.fg }}>{label}</T>
    </Pressable>
  );
  return (
    <View style={{ paddingHorizontal: gutter - 4, paddingVertical: 12, gap: 10, borderTopWidth: first ? 0 : 1, borderTopColor: c.line }}>
      <T v="row2">{s.text}</T>
      <T v="meta" c="mut">{`${s.evidence.n} in ${s.evidence.days} days · ${s.evidence.unopened} unopened`}</T>
      <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
        {s.actions.slice(0, 3).map((a, i) => chip(suggestLabel(a, i === 0), () => void accept(a), i === 0, i === 0 ? `Yes: ${s.text}` : `Rule: ${suggestLabel(a, false)}`))}
        {chip('Not now', () => void dismiss(), false, 'Not now')}
      </View>
    </View>
  );
}
