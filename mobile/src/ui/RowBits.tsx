// Row details shared by thread rows, stack rows and search rows: the subject with the dev ref
// (#482, v1.2.0) set apart in small sans, and the quiet chip line (dev status, invite,
// Double-check, category, projects, delete-on, labels). Logic in dev-core.ts.
import { View } from 'react-native';
import { font, useTheme } from '../theme';
import type { Chip as ChipData, Tone } from './dev-core';
import { Icon } from './Icon';
import { T } from './T';

const MERGED = { light: '#7a3fc8', dark: '#c4a0ff' };

function toneOf(tone: Tone, c: ReturnType<typeof useTheme>['c'], dark: boolean): { bg: string; fg: string; border?: string } {
  switch (tone) {
    case 'acc': return { bg: c.accSub, fg: c.accText };
    case 'ok': return { bg: c.paper2, fg: c.ok };
    case 'bad': return { bg: c.paper2, fg: c.bad };
    case 'merged': return { bg: c.paper2, fg: dark ? MERGED.dark : MERGED.light };
    case 'warn': return { bg: c.warnBg, fg: c.warn };
    case 'label': return { bg: 'transparent', fg: c.fg2, border: c.line2 };
    default: return { bg: c.paper2, fg: c.fg2 };
  }
}

export function Chip({ chip }: { chip: ChipData }) {
  const { c, scheme } = useTheme();
  const k = toneOf(chip.tone, c, scheme === 'dark');
  return (
    <View testID={`chip-${chip.tone}`} style={{ flexDirection: 'row', alignItems: 'center', gap: 4, flexShrink: 0,
      paddingHorizontal: 7, paddingVertical: 1.5, borderRadius: 6, backgroundColor: k.bg,
      borderWidth: k.border ? 1 : 0, borderColor: k.border }}>
      {chip.icon ? <Icon name={chip.icon} color={k.fg} size={10} /> : null}
      <T v="small" weight="medium" numberOfLines={1} style={{ color: k.fg, fontSize: 11, lineHeight: 15 }}>{chip.text}</T>
    </View>
  );
}

/** One line of chips; the line clips rather than wraps (rows keep their height). */
export function Chips({ chips, max = 4 }: { chips: ChipData[]; max?: number }) {
  if (!chips.length) return null;
  return (
    <View testID="row-chips" style={{ flexDirection: 'row', alignItems: 'center', gap: 5, overflow: 'hidden', marginTop: 3 }}>
      {chips.slice(0, max).map((x, i) => <Chip key={`${i}-${x.text}`} chip={x} />)}
    </View>
  );
}

/** The ref before the subject, in small sans, muted (desktop's `.ref`). */
export function Ref({ text }: { text?: string }) {
  if (!text) return null;
  return <T testID="row-ref" c="mut" style={{ fontFamily: font.sansMedium, fontSize: 12.5 }}>{`${text}  `}</T>;
}
