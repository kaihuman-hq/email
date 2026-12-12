// Thread row: two lines (>= 64 pt, grows with the font scale, never clips).
// Line 1: sender + small marks + time. Line 2: subject, then the muted snippet (or a Today note).
// Unread = ink weight, read = muted.
import { memo } from 'react';
import { Pressable, View } from 'react-native';
import type { Thread } from '../api/types';
import { gutter, useTheme } from '../theme';
import { rowTime, untilLabel } from '../time-core';
import { nowS, tzo } from './clock';
import { Icon } from './Icon';
import { T } from './T';
import { Tile } from './Tile';

export const TILE = 38;
export const ROW_TEXT_INSET = gutter + TILE + 14;

export const Row = memo(function Row({ thread, note, onPress, onLongPress, pad = gutter }: {
  thread: Thread; note?: string; onPress?: () => void; onLongPress?: () => void; pad?: number;
}) {
  const { c, t, fontScale } = useTheme();
  const now = nowS();
  const off = tzo();
  const u = thread.unread;
  const sender = thread.from.mine ? 'You' : thread.from.name || thread.from.addr;
  const lines = fontScale > 1.15 ? 2 : 1;
  const marks: string[] = [];
  if (thread.state.todo) marks.push('To do');
  if (thread.state.aside) marks.push('Set aside');
  if (thread.state.snoozed_until) marks.push(untilLabel(thread.state.snoozed_until, now, off));
  return (
    <Pressable
      onPress={onPress}
      onLongPress={onLongPress}
      accessibilityRole="button"
      accessibilityLabel={`${u ? 'Unread. ' : ''}${sender}. ${thread.subject}. ${rowTime(thread.at, now, off)}`}
      style={({ pressed }) => ({
        flexDirection: 'row', alignItems: 'center', minHeight: 66 * Math.max(1, fontScale * 0.9),
        paddingVertical: 12, paddingHorizontal: pad, backgroundColor: pressed ? c.line : 'transparent',
      })}>
      <Tile tile={thread.from.tile} size={TILE} />
      <View style={{ flex: 1, marginLeft: 14, gap: 3 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <T v="row1" weight={u ? 'semi' : 'regular'} c={u ? 'fg' : 'fg2'} numberOfLines={1} style={{ flexShrink: 1 }}>
            {sender}
            {thread.n > 1 ? <T v="meta" c="mut">{`  ${thread.n}`}</T> : null}
          </T>
          <View style={{ flex: 1 }} />
          {thread.att ? <Icon name="clip" color={c.mut} size={13 * Math.min(fontScale, 1.5)} /> : null}
          {marks.map((m) => (
            <T key={m} v="small" weight="medium" c="accText" numberOfLines={1}>{m}</T>
          ))}
          <T v="meta" c={u ? 'fg' : 'mut'} weight={u ? 'medium' : 'regular'}>{rowTime(thread.at, now, off)}</T>
        </View>
        <T v="row2" numberOfLines={lines} c="mut">
          <T v="row2" c={u ? 'fg' : 'fg2'} weight={u ? 'medium' : 'regular'}>{thread.subject || '(no subject)'}</T>
          {note
            ? <T v="row2" style={{ fontFamily: 'Newsreader_400Regular_Italic', fontSize: t.row2.fontSize! * 1.08 }} c="mut">{`  ${note}`}</T>
            : thread.snippet ? `  ${thread.snippet}` : ''}
        </T>
      </View>
    </Pressable>
  );
});
