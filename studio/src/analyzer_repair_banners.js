// analyzer_repair_banners.js
// The Demo Analyzer's two notices about the demo on show that offer to write
// new files next to it: recorded more than one map (Split now,
// analyzer_multimap.js) and damaged partway (Repair now and Repair & Split,
// analyzer_damage.js), drawn together because one's work changes the other.
//
// While the queue repairs or splits the same demo, the scan of what that saved
// included (it can wait minutes behind another scan), the damage notice says
// so in place of its buttons: a repair started here meanwhile would write a
// second copy, `<name>_repaired-2.dem` (#1735). It is drawn again when the
// queue's job begins or ends, so a demo opened before that follows it too.

import { renderMultiMapBanner } from './analyzer_multimap.js';
import { renderDamageBanner } from './analyzer_damage.js';
import { repairAnalyzedDemo, repairSplitAnalyzedDemo } from './analyzer_repair.js';
import { repairableStatus } from './repair_status.js';
import { demoJobOf, isRepairedOutside, watchDemoJobs } from './queue_demo_jobs.js';
import { STRINGS } from './strings.js';

/**
 * @param {object} app  From analyzer_pane.js: onSplit(path, update) splits the
 *   demo at `path`, and relistFolderOf(path) and open(path), analyzer_repair.js's.
 * @returns {{ show(path, report): void, clear(): void }}  `show` draws both
 *   notices for the demo at `path`; `clear` hides them.
 */
export function createRepairBanners({ onSplit, relistFolderOf, open }) {
  /** The demo on show, `{ path, report, queueBusy, repairing }`: how its damage
   *  notice was last drawn, and whether a repair started here runs. */
  let shown = null;
  const multiMapEl = () => document.querySelector('#analyzer-multimap-banner');
  const damageEl = () => document.querySelector('#analyzer-damage-banner');
  const queueWorksOn = (path) => demoJobOf({ path }) !== null;

  function draw(demo) {
    const { path, report } = demo;
    demo.queueBusy = queueWorksOn(path);
    renderMultiMapBanner(multiMapEl(), report, (update) => onSplit(path, update));
    renderDamageBanner(damageEl(), report, repairing(demo, repairAnalyzedDemo), repairing(demo, repairSplitAnalyzedDemo), { queueBusy: demo.queueBusy });
  }

  // Runs `repair` for `demo` from the damage notice. One that found nothing to
  // cut out draws both notices again: the damage notice then says Repair can't
  // fix it, and Split now's tooltip says why it stays greyed out
  // (repair_status.js remembers the verdict).
  function repairing(demo, repair) {
    return async (update) => {
      if (queueWorksOn(demo.path)) return STRINGS.REPAIR.QUEUE_BUSY;
      // The Damaged Demos tab's.
      if (isRepairedOutside(demo)) return STRINGS.REPAIR.ALREADY_RUNNING;
      demo.repairing = true;
      try {
        const text = await repair(demo.path, update, { relistFolderOf, open });
        if (shown === demo && repairableStatus.last(demo.path) === false) draw(demo);
        return text;
      } finally {
        demo.repairing = false;
      }
    };
  }

  // The notice's own running repair keeps its bar; the queue's repair of the
  // same demo is refused by the backend while that writes.
  watchDemoJobs(() => {
    if (shown && !shown.repairing && shown.report.demo_info?.damage && queueWorksOn(shown.path) !== shown.queueBusy) draw(shown);
  });

  return {
    show(path, report) {
      shown = { path, report, queueBusy: false, repairing: false };
      draw(shown);
    },
    clear() {
      shown = null;
      renderMultiMapBanner(multiMapEl(), null);
      renderDamageBanner(damageEl(), null);
    },
  };
}
