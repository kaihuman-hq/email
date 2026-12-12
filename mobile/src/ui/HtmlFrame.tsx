// The original HTML of a message: a WebView with no JavaScript; it fills its box and scrolls itself.
// Links open outside the app.
import { Linking } from 'react-native';
import { WebView } from 'react-native-webview';
import { useTheme } from '../theme';

export function HtmlFrame({ url, headers }: { url: string; headers?: Record<string, string> }) {
  const { c } = useTheme();
  return (
    <WebView
      source={{ uri: url, headers }}
      javaScriptEnabled={false}
      domStorageEnabled={false}
      originWhitelist={['*']}
      style={{ flex: 1, backgroundColor: c.card }}
      setSupportMultipleWindows={false}
      onShouldStartLoadWithRequest={(req) => {
        if (req.url === url || req.url.startsWith('about:')) return true;
        if (req.navigationType === 'click') { Linking.openURL(req.url).catch(() => {}); return false; }
        return true;
      }}
    />
  );
}
