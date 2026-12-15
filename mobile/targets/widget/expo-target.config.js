// iOS widget extension (WidgetKit + an iOS 18 Control Center control), linked by
// @bacons/apple-targets at `expo prebuild`. Colors = "Ink & paper" tokens (src/theme/tokens.ts).
// Plan: docs/plans/mobile4-widgets.md.
/** @type {import('@bacons/apple-targets/app.plugin').ConfigFunction} */
module.exports = (config) => ({
  type: 'widget',
  name: 'KmailWidgets',
  displayName: 'kaihuman Mail',
  deploymentTarget: '17.0',
  frameworks: ['SwiftUI', 'WidgetKit', 'AppIntents'],
  colors: {
    $widgetBackground: { light: '#fffefb', dark: '#18191d' },
    $accent: { light: '#3552bc', dark: '#7fa0fc' },
    ink: { light: '#16181d', dark: '#edebe7' },
    ink2: { light: '#3b3d44', dark: '#c6c4be' },
    mut: { light: '#6c6f76', dark: '#8d8f95' },
    line: { light: '#ebe9e5', dark: '#222328' },
    paper2: { light: '#f1eee7', dark: '#141519' },
    accSub: { light: '#eef2fe', dark: '#1c2338' },
    paper: { light: '#fffefb', dark: '#18191d' },
  },
  entitlements: {
    'com.apple.security.application-groups': config.ios.entitlements['com.apple.security.application-groups'],
    'keychain-access-groups': config.ios.entitlements['keychain-access-groups'],
  },
});
