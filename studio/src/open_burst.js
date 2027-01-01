// open_burst.js
// What one burst of files from Explorer has opened so far (#2079). The copies
// Explorer starts for one selection reach the page within about a second, and
// a slow one can still split them into two batches: a batch that arrives soon
// after the burst began is told as part of it, so a second project does not
// replace the first and a demo already shown is listed with the rest.

/** How soon after a burst began a batch still belongs to it. The live runs
 *  showed every copy handed over within 1.1 s of the first, and the quiet
 *  spell already joins anything under 0.3 s apart. */
export const SAME_BURST_MS = 1000;

export function createBurst() {
  let began = -Infinity;
  let project = null;
  let demo = null;
  let answered = false;
  return {
    /** Starts a batch that arrived at `arrivedAt` (null: nobody handed it
     *  over, so a burst of its own) at clock time `nowMs`. Returns what the
     *  burst opened before it. */
    begin(arrivedAt, nowMs) {
      const same = arrivedAt !== null && arrivedAt - began < SAME_BURST_MS;
      if (!same) {
        began = arrivedAt ?? nowMs;
        project = null;
        demo = null;
        answered = false;
      }
      return { project, demo, answered };
    },
    setProject(path) { project = path; },
    /** The demo the Analyzer shows. */
    setDemo(path) { demo = path; },
    /** The question about the burst's demos was answered: no demo of it is
     *  left to list again, and a copy still on its way is late. */
    setAnswered() { demo = null; answered = true; },
  };
}
