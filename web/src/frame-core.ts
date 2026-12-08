// Height of a message frame: the measured content height when the document is readable
// (frames are same-origin but script-free), else the text-length estimate.
export function frameHeight(measured: number | null | undefined, estimate: number): number {
  if (typeof measured === 'number' && Number.isFinite(measured) && measured > 0) return Math.min(30000, Math.ceil(measured));
  return estimate;
}
