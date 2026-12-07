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
    cssCodeSplit: false,
    rollupOptions: {
      input: 'index.html',
      output: {
        entryFileNames: 'assets/app.js',
        chunkFileNames: 'assets/[name].js',
        assetFileNames: (a) => (a.names?.some((n) => n.endsWith('.css')) ? 'assets/app.css' : 'assets/[name][extname]'),
        codeSplitting: false,
      },
    },
  },
});
