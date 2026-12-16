// Thread row, three calm lines on paper (grows with the font scale, never clips):
// sender in the serif + time; subject; the muted snippet (or Today's italic note).
// Developer mail (GitHub / npm / crates.io) reads like the desktop row: "GitHub · owner/repo" as sender,
// the ref (#482, 2.0.1) before the title; a fourth line of quiet chips when the row has any (dev-core.ts).
// Unread = a solid lime dot before the sender + a heavier serif and ink-dark subject; read = softer ink.
import { memo } from 'react';
import { Pressable, View } from 'react-native';
import type { Thread } from '../api/types';
import { font, gutter, useTheme } from '../theme';
import { rowTime, untilLabel } from '../time-core';
import { Avatar } from './Avatar';
import { rowChips, rowHead } from './dev-core';
import { Chips, Ref } from './RowBits';
import { tzo, useNow } from './clock';
import { Icon } from './Icon';
import { T } from './T';
import { rowWho } from './who-core';

export const TILE = 40;
export const ROW_TEXT_INSET = gutter + TILE + 14;

export const DOT = 8;

/** The unread mark: a solid accent dot, placed right before the sender name (and the header's "N unread"). */
export function UnreadDot({ size = DOT }: { size?: number }) {
  const { c } = useTheme();
  return <View testID="unread-dot" style={{ width: size, height: size, borderRadius: size / 2, backgroundColor: c.mark, borderWidth: 1, borderColor: c.markEdge }} />;
}

/** Small state tag (To do, Set aside, until …): quiet paper chip, no accent. */
export function Tag({ text }: { text: string }) {
  const { c } = useTheme();
  return (
    <View style={{ paddingHorizontal: 7, paddingVertical: 1.5, borderRadius: 6, backgroundColor: c.paper2 }}>
      <T v="small" weight="medium" c="fg2" numberOfLines={1} style={{ fontSize: 11, lineHeight: 15 }}>{text}</T>
    </View>
  );
}

const SELECT_ACTIONS = [{ name: 'select', label: 'Select' }];

export const Row = memo(function Row({ thread, note, onPress, onLongPress, pad = gutter, surface, selecting, selected, onSelect }: {
  thread: Thread; note?: string; onPress?: () => void; onLongPress?: () => void; pad?: number;
  /** Multi-select: the avatar long-press selects; while `selecting` a tap on the row toggles. */
  selecting?: boolean; selected?: boolean; onSelect?: () => void;
  /** Background when not pressed (a card's colour inside a card; default: transparent). */
  surface?: string;
}) {
  const { c, t, fontScale } = useTheme();
  const now = useNow();
  const off = tzo();
  const u = thread.unread;
  const head = rowHead(thread);
  const who = rowWho(thread); // Sent rows: "To: …" and the first recipient's tile
  const sender = thread.to?.length ? who.label : head.sender;
  const chips = rowChips(thread);
  const lines = fontScale > 1.15 ? 2 : 1;
  const marks: string[] = [];
  if (thread.state.todo) marks.push('To do');
  if (thread.state.aside) marks.push('Set aside');
  if (thread.state.snoozed_until) marks.push(untilLabel(thread.state.snoozed_until, now, off));
  const time = rowTime(thread.at, now, off);
  const padY = 15;
  return (
    <Pressable
      onPress={selecting ? onSelect : onPress}
      onLongPress={onLongPress ?? onSelect}
      accessibilityRole="button"
      accessibilityState={selecting || selected ? { selected: !!selected } : undefined}
      accessibilityLabel={`${u ? 'Unread. ' : ''}${sender}. ${head.ref ? `${head.ref} ` : ''}${head.subject}. ${chips.map((x) => `${x.text}. `).join('')}${time}`}
      accessibilityActions={onSelect ? SELECT_ACTIONS : undefined}
      onAccessibilityAction={onSelect ? (e) => { if (e.nativeEvent.actionName === 'select') onSelect(); } : undefined}
      style={({ pressed }) => ({
        flexDirection: 'row', alignItems: 'flex-start', minHeight: 84 * Math.max(1, fontScale * 0.9),
        paddingVertical: padY, paddingHorizontal: pad, backgroundColor: pressed || selected ? c.paper2 : (surface ?? 'transparent'),
      })}>
      {/* Not its own accessible element (no button in a button): screen readers select via the row's action. */}
      <Pressable
        accessible={false} testID={`select-${thread.id}`}
        hitSlop={4} disabled={!onSelect} onLongPress={onSelect} onPress={selecting ? onSelect : onPress} style={{ paddingTop: 2 }}>
        {selected ? (
          <View style={{ width: TILE, height: TILE, borderRadius: TILE / 2, backgroundColor: c.acc, alignItems: 'center', justifyContent: 'center' }}>
            <Icon name="check" color={c.onAcc} size={18} />
          </View>
        ) : (
          <Avatar tile={who.who.tile} addr={who.who.addr} name={who.avatarName} size={TILE} />
        )}
      </Pressable>
      <View style={{ flex: 1, marginLeft: 14, gap: 2 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          {u ? <UnreadDot /> : null}
          <T v="sender" c={u ? 'fg' : 'fg2'} numberOfLines={1}
            style={{ flexShrink: 1, fontFamily: u ? font.serifMedium : font.serif }}>
            {sender}
          </T>
          {thread.n > 1 ? <T v="time" c="mut">{thread.n}</T> : null}
          <View style={{ flex: 1 }} />
          {thread.att ? <Icon name="clip" color={c.mut} size={12 * Math.min(fontScale, 1.5)} /> : null}
          <T v="time" c={u ? 'fg2' : 'mut'}>{time}</T>
        </View>
        <T v="subject" c={u ? 'fg' : 'fg2'} weight={u ? 'medium' : 'regular'} numberOfLines={lines}>
          <Ref text={head.ref} />{head.subject}
        </T>
        {note ? (
          <T v="snippet" c="mut" numberOfLines={lines}
            style={{ fontFamily: font.serifItalic, fontSize: t.snippet.fontSize! * 1.1 }}>{note}</T>
        ) : thread.snippet || marks.length ? (
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            {marks.map((m) => <Tag key={m} text={m} />)}
            <T v="snippet" c="mut" numberOfLines={lines} style={{ flex: 1 }}>{thread.snippet}</T>
          </View>
        ) : null}
        <Chips chips={chips} />
      </View>
    </Pressable>
  );
});
