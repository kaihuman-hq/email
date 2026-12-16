// In-app attachment viewer: images (pinch zoom on iOS), PDFs (WebView on iOS, an iframe on web; Android
// hands PDFs to the share sheet), text and Markdown as a reading view. Anything else shows a file card with
// Share (native) / Download (web). The top pill always offers Share / Download.
import { createElement, useEffect, useState } from 'react';
import { ActivityIndicator, Image, Platform, ScrollView, View, useWindowDimensions } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import * as Sharing from 'expo-sharing';
import { WebView } from 'react-native-webview';
import { useApi, useMode } from '../src/api/client';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { font } from '../src/theme/tokens';
import { isMarkdown, kindOf, mdLines, safeName, sizeText, viewerKind } from '../src/thread/att-core.ts';
import { loadAtt, type Loaded } from '../src/thread/att-load';
import { Bar, IconButton } from '../src/ui/Bar';
import { Button } from '../src/ui/Button';
import { Icon } from '../src/ui/Icon';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { T } from '../src/ui/T';

export default function Attachment() {
  const { c } = useTheme();
  const api = useApi();
  const mode = useMode();
  const p = useLocalSearchParams<{ msg: string; n: string; name?: string; type?: string; size?: string }>();
  const name = p.name ?? 'attachment';
  const type = p.type ?? '';
  const kind0 = viewerKind(type, name);
  // Android WebView renders no PDF: the share sheet opens it in a PDF app.
  const kind = kind0 === 'pdf' && Platform.OS === 'android' ? 'other' : kind0;
  const [got, setGot] = useState<Loaded | null>(null);
  const [err, setErr] = useState(false);
  const [ratio, setRatio] = useState(1);
  const { width } = useWindowDimensions();
  const token = mode?.kind === 'server' ? mode.token : undefined;

  useEffect(() => {
    let live = true;
    loadAtt(api.attachmentUrl(p.msg, Number(p.n)), token, type, name, kind === 'text')
      .then((l) => { if (live) setGot(l); }, () => { if (live) setErr(true); });
    return () => { live = false; };
  }, [api, p.msg, p.n, token, type, name, kind]);
  useEffect(() => {
    if (kind === 'image' && got?.uri) Image.getSize(got.uri, (w, h) => { if (w && h) setRatio(w / h); }, () => {});
  }, [kind, got]);
  useEffect(() => () => { if (Platform.OS === 'web' && got?.uri.startsWith('blob:')) URL.revokeObjectURL(got.uri); }, [got]);

  const share = async () => {
    if (!got?.uri) return;
    if (Platform.OS === 'web') {
      const a = document.createElement('a');
      a.href = got.uri; a.download = safeName(name); a.click();
      return;
    }
    await Sharing.shareAsync(got.uri, /\.[a-z0-9]+$/i.test(safeName(name)) ? undefined : { mimeType: type });
  };
  const meta = [kindOf(type, name), sizeText(Number(p.size) || undefined)].filter(Boolean).join(' · ');

  let body: React.ReactNode;
  if (err) body = <Note icon="close" title="The file could not be loaded." line="Check the connection and try again." />;
  else if (!got) body = <View style={{ paddingTop: 60 }}><ActivityIndicator color={c.mut} /></View>;
  else if (got.demo) body = <Note icon="clip" title="Files open on your own server." line="The demo has no real attachments." />;
  else if (kind === 'image') {
    body = (
      <ScrollView maximumZoomScale={4} minimumZoomScale={1} centerContent contentContainerStyle={{ flexGrow: 1, justifyContent: 'center' }}>
        <Image source={{ uri: got.uri }} accessibilityLabel={name} resizeMode="contain" style={{ width, height: width / ratio }} />
      </ScrollView>
    );
  } else if (kind === 'pdf') {
    body = Platform.OS === 'web'
      ? createElement('iframe', { src: got.uri, title: name, style: { border: 0, width: '100%', height: '100%', display: 'block', background: '#fff' } })
      : <WebView source={{ uri: got.uri }} originWhitelist={['*']} allowFileAccess allowingReadAccessToURL={got.uri} style={{ flex: 1, backgroundColor: c.bg }} />;
  } else if (kind === 'text') {
    body = (
      <ScrollView contentContainerStyle={{ paddingBottom: 60 }}>
        <ScreenTitle title={name} sub={meta} lines={3} />
        <View style={{ paddingHorizontal: gutter }}>
          {isMarkdown(type, name) ? <Markdown text={got.text ?? ''} /> : (
            <T v="body" selectable style={{ fontFamily: Platform.select({ ios: 'Menlo', default: 'monospace' }), fontSize: 13.5, lineHeight: 20 }}>{got.text}</T>
          )}
        </View>
      </ScrollView>
    );
  } else {
    body = (
      <View style={{ gap: 18 }}>
        <ScreenTitle title={name} sub={meta} lines={3} />
        <Button style={{ marginHorizontal: gutter }} label={Platform.OS === 'web' ? 'Download' : 'Open with…'} kind="accent" wide onPress={() => { void share(); }} />
      </View>
    );
  }
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack()} title={kind === 'text' || kind === 'other' ? undefined : name}
        right={got?.uri ? <IconButton icon="up" label={Platform.OS === 'web' ? 'Download' : 'Share'} onPress={() => { void share(); }} /> : null} />
      <View style={{ flex: 1 }}>{body}</View>
    </View>
  );
}

function Note({ icon, title, line }: { icon: 'close' | 'clip'; title: string; line: string }) {
  const { c } = useTheme();
  return (
    <View style={{ alignItems: 'center', paddingTop: 80, paddingHorizontal: gutter * 2, gap: 8 }}>
      <Icon name={icon} color={c.mut} size={22} />
      <T v="headline" style={{ textAlign: 'center' }}>{title}</T>
      <T v="meta" c="mut" style={{ textAlign: 'center' }}>{line}</T>
    </View>
  );
}

function Markdown({ text }: { text: string }) {
  const { c } = useTheme();
  return (
    <View style={{ gap: 4 }}>
      {mdLines(text).map((l, i) => {
        if (l.k === 'gap') return <View key={i} style={{ height: 8 }} />;
        if (l.k === 'h') return <T key={i} v={l.level === 1 ? 'title' : 'headline'} style={{ marginTop: 10 }}>{l.text}</T>;
        if (l.k === 'li') return <View key={i} style={{ flexDirection: 'row', gap: 10 }}><T v="body" c="mut">•</T><T v="body" selectable style={{ flex: 1 }}>{l.text}</T></View>;
        if (l.k === 'quote') return <View key={i} style={{ borderLeftWidth: 3, borderLeftColor: c.line2, paddingLeft: 12 }}><T v="body" c="fg2" selectable>{l.text}</T></View>;
        if (l.k === 'code') return <T key={i} v="body" selectable style={{ fontFamily: Platform.select({ ios: 'Menlo', default: 'monospace' }), fontSize: 13.5, lineHeight: 20, backgroundColor: c.paper2, paddingHorizontal: 8 }}>{l.text || ' '}</T>;
        return <T key={i} v="body" selectable>{l.text}</T>;
      })}
    </View>
  );
}
