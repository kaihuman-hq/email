// Heat map: one accessible element per week column, Mon at the top, scrolled to the newest end.
import { useMemo, useRef } from 'react';
import { ScrollView, View, type ScrollViewInstance } from 'react-native';
import { gutter, useTheme } from '../theme';
import { T } from '../ui/T';
import { columnSummary, weeks } from './heat-core';

const OPACITY = [0.08, 0.28, 0.5, 0.74, 1];

export function Heat({ firstDay, days, levels }: { firstDay: string; days: number[]; levels: number[] }) {
  const { c, fontScale } = useTheme();
  const cols = useMemo(() => weeks(firstDay, days, levels), [firstDay, days, levels]);
  const ref = useRef<ScrollViewInstance>(null);
  const cell = 13 * Math.min(Math.max(fontScale, 1), 1.4);
  const gap = 3;
  return (
    <View style={{ gap: 10 }}>
      <T v="eyebrow" c="mut" style={{ paddingHorizontal: gutter }}>Last 12 months</T>
      <ScrollView ref={ref} horizontal showsHorizontalScrollIndicator={false}
        onContentSizeChange={() => ref.current?.scrollToEnd({ animated: false })}
        contentContainerStyle={{ paddingHorizontal: gutter, gap }} accessibilityLabel="Mail heat map, one column per week">
        {cols.map((col, i) => (
          <View key={i} accessible accessibilityRole="text" accessibilityLabel={columnSummary(col)} style={{ gap }}>
            {col.map((d, j) => (
              <View key={j} style={{ width: cell, height: cell, borderRadius: 3,
                backgroundColor: d ? c.acc : 'transparent', opacity: d ? OPACITY[Math.min(4, Math.max(0, d.level))] : 1 }} />
            ))}
          </View>
        ))}
      </ScrollView>
    </View>
  );
}
