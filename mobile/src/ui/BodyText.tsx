// Plain-text mail body: native, selectable text; links are tappable; quoted lines ("> ...") muted.
import { memo } from 'react';
import { Linking } from 'react-native';
import { useTheme } from '../theme';
import { T } from './T';

const URL = /(https?:\/\/[^\s<>()]+[^\s<>().,;:!?'"])|([\w.+-]+@[\w-]+\.[\w.-]+\w)/g;

function pieces(line: string): { text: string; href?: string }[] {
  const out: { text: string; href?: string }[] = [];
  let last = 0;
  for (const m of line.matchAll(URL)) {
    const i = m.index ?? 0;
    if (i > last) out.push({ text: line.slice(last, i) });
    out.push({ text: m[0], href: m[1] ? m[0] : `mailto:${m[0]}` });
    last = i + m[0].length;
  }
  if (last < line.length) out.push({ text: line.slice(last) });
  return out;
}

export const BodyText = memo(function BodyText({ text }: { text: string }) {
  const { c } = useTheme();
  const lines = text.replace(/\r\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim().split('\n');
  return (
    <T v="body" selectable c="fg">
      {lines.map((line, li) => {
        const quoted = /^\s*>/.test(line);
        return (
          <T key={li} v="body" c={quoted ? 'mut' : 'fg'}>
            {pieces(line).map((p, pi) => p.href ? (
              <T key={pi} v="body" c="accText" style={{ textDecorationLine: 'underline', textDecorationColor: c.line2 }}
                onPress={() => { Linking.openURL(p.href!).catch(() => {}); }} accessibilityRole="link">{p.text}</T>
            ) : p.text)}
            {li < lines.length - 1 ? '\n' : ''}
          </T>
        );
      })}
    </T>
  );
});
