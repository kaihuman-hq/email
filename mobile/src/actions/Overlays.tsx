// M2's app-wide overlays: the undo pill and the shared Later sheet. Mount once, last in the layout.
import { PillHost } from './PillHost';
import { LaterHost } from '../sheets/LaterHost';

export function Overlays() {
  return (
    <>
      <LaterHost />
      <PillHost />
    </>
  );
}
