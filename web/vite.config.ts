import { build, defineConfig, type Plugin } from 'vite';
import solid from 'vite-plugin-solid';

// `assets/auth.js` (passkey buttons, loaded only by the auth pages) is a second, separate
// build after the app: `codeSplitting: false` allows one input per build, and app.js must
// not change shape.
const authEntry = (): Plugin => ({
  name: 'auth-entry',
  apply: 'build',
  async closeBundle() {
    await build({
      configFile: false,
      publicDir: false,
      logLevel: 'warn',
      build: {
        outDir: 'dist',
        emptyOutDir: false,
        rollupOptions: {
          input: 'src/auth.ts',
          output: { entryFileNames: 'assets/auth.js', codeSplitting: false },
        },
      },
    });
  },
});

// fix3: the palette chunk (and what it imports) is fetched at low priority while the page loads, so a
// `Ctrl K` in the first seconds only waits for module evaluation, not for the network.
const preloadChunks = (names: string[]): Plugin => ({
  name: 'preload-chunks',
  apply: 'build',
  transformIndexHtml: {
    order: 'post',
    handler(_html, ctx) {
      const out = Object.values(ctx.bundle ?? {});
      const files = new Set<string>();
      const add = (f: string) => {
        const c = out.find((o) => o.type === 'chunk' && o.fileName === f);
        if (!c || c.type !== 'chunk' || c.isEntry || files.has(f)) return;
        files.add(f);
        c.imports.forEach(add);
      };
      for (const o of out) if (o.type === 'chunk' && names.includes(o.name) && !o.isEntry) add(o.fileName);
      return [...files].map((f) => ({ tag: 'link', attrs: { rel: 'modulepreload', href: `/${f}`, fetchpriority: 'low' }, injectTo: 'head' as const }));
    },
  },
});

// Offline (native-feel): `assets/files.json` lists the app's code, lazy chunks included, for the
// service worker to fetch ahead (`sw.js` precache), so every view opens without a connection.
const offlineFiles = (): Plugin => ({
  name: 'offline-files',
  apply: 'build',
  generateBundle(_opts, bundle) {
    const files = Object.keys(bundle).filter((f) => f.startsWith('assets/') && !f.endsWith('.map')).map((f) => `/${f}`).sort();
    this.emitFile({ type: 'asset', fileName: 'assets/files.json', source: JSON.stringify(files) });
  },
});

export default defineConfig({
  plugins: [solid(), authEntry(), preloadChunks(['palette']), offlineFiles()],
  build: {
    outDir: 'dist',
    // v21: dynamic imports (calendar, on-device AI) are chunks under `assets/c/` with hashed names,
    // served `immutable` (`_headers`, `routes::static_asset`); entry files keep fixed names (no-cache).
    cssCodeSplit: true,
    modulePreload: false,
    rollupOptions: {
      input: 'index.html',
      output: {
        entryFileNames: 'assets/app.js',
        chunkFileNames: 'assets/c/[name]-[hash].js',
        assetFileNames: (a) => {
          const css = a.names?.some((n) => n.endsWith('.css'));
          if (css && a.names?.some((n) => /^(index|main|app)\.css$/.test(n))) return 'assets/app.css';
          return css ? 'assets/c/[name]-[hash][extname]' : 'assets/[name][extname]';
        },
      },
    },
  },
});
