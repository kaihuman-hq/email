// More sheet (top action space `⋯` on Today / Mail): every screen the dock has no button for, from src/nav/more-core.ts. Rows not
// built yet stay visible but inert ("Coming soon"). A pick closes the sheet, then opens the route.
import { Pressable, View } from 'react-native';
import { router } from 'expo-router';
import { useHome } from '../data/queries';
import { moreRows, rowLabel, type MoreRow } from '../nav/more-core.ts';
import { gutter, useTheme } from '../theme';
import { Sheet } from '../ui/Sheet';
import { T } from '../ui/T';

const CLOSE_MS = 200; // the sheet's fall (180 ms), so a modal route is not presented under it

function Row({ row, onPick }: { row: MoreRow; onPick: (r: MoreRow) => void }) {
  const { c, fontScale } = useTheme();
  return (
    <Pressable onPress={row.ready ? () => onPick(row) : undefined} disabled={!row.ready}
      accessibilityRole="button" accessibilityLabel={rowLabel(row)} accessibilityState={{ disabled: !row.ready }}
      style={({ pressed }) => ({ minHeight: 52 * Math.max(1, fontScale * 0.9), paddingHorizontal: gutter, paddingVertical: 10,
        flexDirection: 'row', alignItems: 'center', gap: 12, backgroundColor: pressed ? c.line : 'transparent' })}>
      <View style={{ flex: 1 }}>
        <T v="ui" weight="medium" c={row.ready ? 'fg' : 'mut'}>{row.label}</T>
        {row.ready ? null : <T v="meta" c="mut">Coming soon</T>}
      </View>
      {row.badge ? (
        <View style={{ minWidth: 22, paddingHorizontal: 7, paddingVertical: 2, borderRadius: 99, backgroundColor: c.bad, alignItems: 'center' }}>
          <T v="meta" weight="semi" style={{ color: c.bg }}>{String(row.badge)}</T>
        </View>
      ) : null}
    </Pressable>
  );
}

export function MoreSheet({ visible, onClose }: { visible: boolean; onClose: () => void }) {
  const counts = useHome().data?.counts;
  const pick = (row: MoreRow) => {
    onClose();
    setTimeout(() => router.push(row.route as never), CLOSE_MS);
  };
  return (
    <Sheet visible={visible} onClose={onClose} title="More">
      {moreRows(counts).map((row) => <Row key={row.key} row={row} onPick={pick} />)}
    </Sheet>
  );
}
