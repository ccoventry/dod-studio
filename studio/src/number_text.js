// number_text.js: how the new look writes a number, "43,053", the same on every PC.

export function withCommas(n) {
  return Number(n).toLocaleString('en-US');
}
