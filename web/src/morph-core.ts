// Pure morph rules (`motion.ts`).

/** A lazy part (`hx-trigger="load"`) the server sends empty, morphed onto the filled copy of the
 * same URL: keep the filled one (it is re-fetched after the morph). */
export const keepLazy = (o: Element, n: Element): boolean =>
  o.nodeType === 1 && n.nodeType === 1 && !!o.firstChild && !n.firstChild
  && o.getAttribute('hx-trigger') === 'load' && n.getAttribute('hx-trigger') === 'load'
  && !!o.getAttribute('hx-get') && n.getAttribute('hx-get') === o.getAttribute('hx-get');
