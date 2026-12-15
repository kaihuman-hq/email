// Web: a sandboxed iframe (no scripts, no same-origin); links open in a new tab.
import { createElement } from 'react';
import { View } from 'react-native';
import { useTheme } from '../theme';

export function HtmlFrame({ url }: { url: string; headers?: Record<string, string> }) {
  const { c } = useTheme();
  return (
    <View style={{ flex: 1, backgroundColor: c.card }}>
      {createElement('iframe', {
        src: url, title: 'Original message', sandbox: 'allow-popups allow-popups-to-escape-sandbox',
        referrerPolicy: 'no-referrer',
        style: { border: 0, width: '100%', height: '100%', display: 'block', background: '#fff' },
      })}
    </View>
  );
}
