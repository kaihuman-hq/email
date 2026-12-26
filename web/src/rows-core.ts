// Row visibility from the DOM alone (fix WP-6): no layout read, so `rows()` never forces a layout.
// Mirrors the CSS that hides rows (`app.css`: `.stack-items > li { display: none }` unless the
// stack is open or the member is `.needs`); rows on their way out (`.leaving`) never count.
// `#app.has-pane #list` uses `content-visibility: hidden` (was `visibility: hidden`): rows stay shown.
export interface El {
  closest(sel: string): El | null;
  classList: { contains(c: string): boolean };
}

export function rowShown(r: El): boolean {
  if (r.closest('.leaving')) return false;
  const li = r.closest('.stack-items > li');
  if (!li || li.classList.contains('needs')) return true;
  return !!li.closest('li.stack')?.classList.contains('open');
}
