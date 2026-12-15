// View strip: one pill per main view under the Mail title (strip-core.ts). Active pill = filled ink;
// unread count in the accent (the same blue as the unread dot). Scrolls sideways; keeps the active
// pill in sight. Used twice on the Mail screen: in the header and as the sticky copy.
import { useEffect, useRef } from 'react';
import { Pressable, ScrollView, View, type ScrollViewInstance } from 'react-native';
import type { Counts, View as MailView } from '../api/types';
import { gutter, useTheme } from '../theme';
import { stripItems } from './strip-core';
import { T } from './T';

export function ViewStrip({ counts, active, onSelect }: {
  counts: Counts; active: MailView; onSelect: (v: MailView, route?: string) => void;
}) {
  const { c, fontScale } = useTheme();
  const ref = useRef<ScrollViewInstance>(null);
  const xs = useRef<Partial<Record<MailView, number>>>({});
  const items = stripItems(counts, active);
  const h = 34 * Math.min(Math.max(fontScale, 1), 1.4);
  useEffect(() => {
    const x = xs.current[active];
    if (x != null) ref.current?.scrollTo({ x: Math.max(0, x - gutter * 2), animated: true });
  }, [active]);
  return (
    <ScrollView ref={ref} horizontal showsHorizontalScrollIndicator={false} accessibilityRole="tablist"
      contentContainerStyle={{ paddingHorizontal: gutter, gap: 8, alignItems: 'center' }}>
      {items.map((it) => (
        <Pressable key={it.view} testID={`view-pill-${it.view}`}
          onLayout={(e) => { xs.current[it.view] = e.nativeEvent.layout.x; }}
          onPress={() => onSelect(it.view, it.route)}
          accessibilityRole="tab" accessibilityState={{ selected: it.active }} aria-selected={it.active}
          accessibilityLabel={`${it.label}${it.badge ? `, ${it.badge} ${it.view === 'screener' ? 'waiting' : 'unread'}` : ''}`}
          style={({ pressed }) => ({
            flexDirection: 'row', alignItems: 'center', gap: 6, height: h, paddingHorizontal: 14, borderRadius: 999,
            backgroundColor: it.active ? c.fg : pressed ? c.paper2 : 'transparent',
            borderWidth: 1, borderColor: it.active ? c.fg : c.line2,
          })}>
          <T v="ui" weight={it.active ? 'semi' : 'medium'} numberOfLines={1}
            style={{ color: it.active ? c.bg : c.fg2 }}>{it.label}</T>
          {it.badge ? (
            <T v="small" weight="semi" numberOfLines={1}
              style={{ color: it.active ? c.bg : c.mark, opacity: it.active ? 0.75 : 1 }}>{it.badge}</T>
          ) : null}
        </Pressable>
      ))}
      <View style={{ width: 4 }} />
    </ScrollView>
  );
}
