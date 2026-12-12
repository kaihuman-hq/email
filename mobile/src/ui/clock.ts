// Wall clock for formatting: unix seconds and the local offset (as Date.getTimezoneOffset()).
export const nowS = () => Math.floor(Date.now() / 1000);
export const tzo = () => new Date().getTimezoneOffset();
