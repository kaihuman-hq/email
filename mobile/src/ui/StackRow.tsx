// Stack row: a small pile of paper. In a list it is a lifted card with two sheets peeking out
// below it (more of them for bigger stacks); inside a Today card (`flat`) only the avatar is piled.
// Title in the serif, the count, the newest subject, the time.
import { memo } from 'react';
import { Pressable, View } from 'react-native';
import type { Stack } from '../api/types';
import { font, gutter, lift, useTheme } from '../theme';
import { rowTime } from '../time-core';
import { Avatar } from './Avatar';
import { tzo, useNow } from './clock';
import { rowChips, rowHead } from './dev-core';
import { TILE, UnreadDot } from './Row';
import { Chip, Ref } from './RowBits';
import { T } from './T';

/** Horizontal margin of a list stack card (its text lines up with thread rows). */
const CARD_X = 12;

function Pile({ stack }: { stack: Stack }) {
  const { c } = useTheme();
  const from = stack.newest.from;
  const sheet = (dx: number, o: number) => (
    <View style={{ position: 'absolute', left: dx, top: -dx / 2, width: TILE, height: TILE, borderRadius: TILE * 0.3,
      backgroundColor: c.paper2, borderWidth: 1, borderColor: c.edge, opacity: o }} />
  );
  return (
    <View style={{ width: TILE + 6, height: TILE }}>
      {sheet(6, 0.7)}
      {sheet(3, 1)}
      <Avatar tile={from.tile} addr={from.addr} name={from.name} size={TILE} ring={false} />
    </View>
  );
}

function Body({ stack, lines }: { stack: Stack; lines: number }) {
  const now = useNow();
  const u = stack.unread > 0;
  const head = rowHead(stack.newest);
  // The newest member's dev status / attention chip (Failed, Merged, Review requested).
  const lead = stack.newest.dev ? rowChips({ ...stack.newest, labels: [], projects: [], invite: undefined, warn: undefined, category: undefined })[0] : undefined;
  return (
    <View style={{ flex: 1, marginLeft: 14, gap: 2 }}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
        {u ? <UnreadDot /> : null}
        <T v="sender" c={u ? 'fg' : 'fg2'} numberOfLines={1} style={{ flexShrink: 1, fontFamily: u ? font.serifMedium : font.serif }}>
          {stack.title}
        </T>
        <View style={{ flex: 1 }} />
        <T v="time" c={u ? 'fg2' : 'mut'}>{rowTime(stack.at, now, tzo())}</T>
      </View>
      <T v="subject" c={u ? 'fg' : 'fg2'} weight={u ? 'medium' : 'regular'} numberOfLines={lines}>
        <Ref text={head.ref} />{head.subject}
      </T>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        {lead ? <Chip chip={lead} /> : null}
        <T v="snippet" c="mut" numberOfLines={1} style={{ flexShrink: 1 }}>
          {`${stack.n} conversations${u ? ` · ${stack.unread} unread` : ''}`}
        </T>
      </View>
    </View>
  );
}

export const StackRow = memo(function StackRow({ stack, onPress, onLongPress, pad = gutter, flat, surface }: {
  stack: Stack; onPress?: () => void; onLongPress?: () => void; pad?: number;
  /** Inside a card: no paper pile around the row, only the piled avatar. */
  flat?: boolean; surface?: string;
}) {
  const { c, fontScale } = useTheme();
  const u = stack.unread > 0;
  const lines = fontScale > 1.15 ? 2 : 1;
  const label = `Stack ${stack.title}, ${stack.n} conversations${u ? `, ${stack.unread} unread` : ''}`;
  if (flat) {
    return (
      <Pressable onPress={onPress} onLongPress={onLongPress} accessibilityRole="button" accessibilityLabel={label}
        style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'flex-start', paddingVertical: 15, paddingHorizontal: pad,
          minHeight: 84 * Math.max(1, fontScale * 0.9), backgroundColor: pressed ? c.paper2 : (surface ?? 'transparent') })}>
        <View style={{ paddingTop: 4, marginRight: -6 }}><Pile stack={stack} /></View>
        <Body stack={stack} lines={lines} />
      </Pressable>
    );
  }
  const inner = pad - CARD_X;
  const sheets = stack.n > 2 ? 2 : 1;
  return (
    <View style={{ paddingHorizontal: CARD_X, paddingTop: 10, paddingBottom: 10 + sheets * 6 }}>
      {sheets > 1 ? (
        <View style={{ position: 'absolute', left: CARD_X + 16, right: CARD_X + 16, top: 30, bottom: 10,
          borderRadius: 16, backgroundColor: c.paper2, borderWidth: 1, borderColor: c.line, ...lift(c, 1) }} />
      ) : null}
      <View style={{ position: 'absolute', left: CARD_X + 8, right: CARD_X + 8, top: 20, bottom: 10 + (sheets - 1) * 6,
        borderRadius: 16, backgroundColor: c.card, borderWidth: 1, borderColor: c.line2 }} />
      <Pressable onPress={onPress} onLongPress={onLongPress} accessibilityRole="button" accessibilityLabel={label}
        style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'flex-start', borderRadius: 16, paddingVertical: 14,
          paddingHorizontal: inner, minHeight: 80 * Math.max(1, fontScale * 0.9), borderWidth: 1, borderColor: c.edge,
          backgroundColor: pressed ? c.paper2 : c.card, ...lift(c, 1) })}>
        <View style={{ paddingTop: 2 }}>
          <Avatar tile={stack.newest.from.tile} addr={stack.newest.from.addr} name={stack.newest.from.name} size={TILE} ring={false} />
        </View>
        <Body stack={stack} lines={lines} />
      </Pressable>
    </View>
  );
});
