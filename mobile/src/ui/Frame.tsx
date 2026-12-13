// Native: no frame. The web export draws a fake status bar for screenshots (Frame.web.tsx).
import type { ReactNode } from 'react';

export function Frame({ children }: { children: ReactNode }) {
  return <>{children}</>;
}
