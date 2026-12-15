// View strip: one pill per main view under the Mail title (strip-core.ts), like Apple Mail's
// category bar: inactive pills are an icon (an accent dot when something is unread), the active one is
// filled ink with icon + label + count. Scrolls sideways; keeps the active pill in sight. Used twice on
// the Mail screen: in the header and as the sticky copy.
import { useEffect, useRef } from 'react';
import { Pressable, ScrollView, View, type ScrollViewInstance } from 'react-native';
import type { Counts, View as MailView } from '../api/types';
import { gutter, useTheme } from '../theme';
import { Icon } from './Icon';
import { pillLabel, stripItems } from './strip-core';
import { T } from './T';

export function ViewStrip({ counts, active, onSelect }: {
  counts: Counts; active: MailView; onSelect: (v: MailView, route?: string) => void;
}) {
  const { c, fontScale } = useTheme();
  const ref = useRef<ScrollViewInstance>(null);
  const xs = useRef<Partial<Record<MailView, number>>>({});
  const items = stripItems(counts, active);
  const k = Math.min(Math.max(fontScale, 1), 1.4);
  const h = 34 * k;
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
          accessibilityLabel={pillLabel(it)}
          style={({ pressed }) => ({
            flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 7, height: h, minWidth: h + 8,
            paddingHorizontal: it.active ? 14 : 0, borderRadius: 999,
            backgroundColor: it.active ? c.fg : pressed ? c.paper2 : 'transparent',
            borderWidth: 1, borderColor: it.active ? c.fg : c.line2,
          })}>
          <View>
            <Icon name={it.icon} color={it.active ? c.bg : c.fg2} size={16 * k} />
            {!it.active && it.badge ? (
              <View style={{ position: 'absolute', top: -3, right: -5, width: 7, height: 7, borderRadius: 7, backgroundColor: c.mark,
                borderWidth: 1, borderColor: c.bg }} />
            ) : null}
          </View>
          {it.active ? (
            <T v="ui" weight="semi" numberOfLines={1} style={{ color: c.bg }}>{it.label}</T>
          ) : null}
          {it.active && it.badge ? (
            <T v="small" weight="semi" numberOfLines={1} style={{ color: c.bg, opacity: 0.75 }}>{it.badge}</T>
          ) : null}
        </Pressable>
      ))}
      <View style={{ width: 4 }} />
    </ScrollView>
  );
}
