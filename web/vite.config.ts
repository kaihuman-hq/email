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

export default defineConfig({
  plugins: [solid(), authEntry()],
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
