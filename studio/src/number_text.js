// number_text.js: how a big number is written, "43,053", the same on every PC.

export function withCommas(n) {
  return Number(n).toLocaleString('en-US');
}
