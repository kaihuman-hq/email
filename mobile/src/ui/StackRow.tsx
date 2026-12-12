// Stack row: a tile with a stacked edge behind it, the stack title, "5 · newest subject".
import { memo } from 'react';
import { Pressable, View } from 'react-native';
import type { Stack } from '../api/types';
import { gutter, useTheme } from '../theme';
import { rowTime } from '../time-core';
import { nowS, tzo } from './clock';
import { T } from './T';
import { Tile } from './Tile';
import { TILE } from './Row';

export const StackRow = memo(function StackRow({ stack, onPress, onLongPress, pad = gutter }: {
  stack: Stack; onPress?: () => void; onLongPress?: () => void; pad?: number;
}) {
  const { c, fontScale } = useTheme();
  const u = stack.unread > 0;
  const lines = fontScale > 1.15 ? 2 : 1;
  return (
    <Pressable
      onPress={onPress}
      onLongPress={onLongPress}
      accessibilityRole="button"
      accessibilityLabel={`Stack ${stack.title}, ${stack.n} conversations${u ? `, ${stack.unread} unread` : ''}`}
      style={({ pressed }) => ({
        flexDirection: 'row', alignItems: 'center', minHeight: 66 * Math.max(1, fontScale * 0.9),
        paddingVertical: 12, paddingHorizontal: pad, backgroundColor: pressed ? c.line : 'transparent',
      })}>
      <View style={{ width: TILE, height: TILE }}>
        <View style={{ position: 'absolute', left: 7, top: 0, opacity: 0.6, width: TILE, height: TILE, borderRadius: TILE,
          borderWidth: 1, borderColor: c.line2, backgroundColor: c.bg }} />
        <View style={{ position: 'absolute', left: 3.5, top: 0, width: TILE, height: TILE, borderRadius: TILE,
          borderWidth: 1, borderColor: c.line2, backgroundColor: c.bg }} />
        <View style={{ backgroundColor: c.bg, borderRadius: TILE }}>
          <Tile tile={stack.newest.from.tile} size={TILE} />
        </View>
      </View>
      <View style={{ flex: 1, marginLeft: 14, gap: 3 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <T v="row1" weight={u ? 'semi' : 'regular'} c={u ? 'fg' : 'fg2'} numberOfLines={1} style={{ flexShrink: 1 }}>{stack.title}</T>
          <View style={{ flex: 1 }} />
          <T v="meta" c={u ? 'fg' : 'mut'} weight={u ? 'medium' : 'regular'}>{rowTime(stack.at, nowS(), tzo())}</T>
        </View>
        <T v="row2" c="mut" numberOfLines={lines}>
          <T v="row2" c={u ? 'fg' : 'fg2'} weight="medium">{`${stack.n}`}</T>
          {`  ·  ${stack.newest.subject}`}
        </T>
      </View>
    </Pressable>
  );
});
