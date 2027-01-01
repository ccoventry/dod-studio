// nav.js — shared top-nav tab switching. Extracted from main.js so panes that
// need to jump to a different tab programmatically (e.g. detail_pane.js's
// "View Match Telemetry" button jumping to the Demo Analyzer tab) can call it
// without creating a circular import with main.js.

/** Sent on the window each time a page is picked, the one already open too, by a
 *  button or by one of Studio's own jumps: the new look's Help and Setup cover the
 *  page these buttons open, and make way for it (page_shell.js). */
export const PAGE_PICKED = 'pagepicked';

let covered = false;

/** Whether one of the new look's pages stands over the one today's buttons opened
 *  (page_shell.js says so): that page's keys are off meanwhile. */
export const isPageCovered = () => covered;
export function setPageCovered(on) {
  covered = on;
}

const announce = () => globalThis.window?.dispatchEvent?.(new Event(PAGE_PICKED));

// In-workflow Studio phase — dev's SelectTab::Highlights/Configuration live
// inside the single continuous Studio destination, not as separate top-level
// nav tabs ("Batch Capture Config" was DRIFT, see docs/archive/tauri_parity_audit.md
// Area 1; Render Studio's own top-level tab was folded in the same way for
// #81). 'highlights' shows the Master Queue's detail view; 'render' shows
// the Render Studio job panel; 'configuration' shows Path Routing/Timing/
// Destinations/Custom Commands/Render Output.
let activeCaptureDetailSubtab = 'highlights';

function applyCaptureDetailSubtabDisplay() {
  const workspacePane = document.querySelector('#pane-workspace');
  const splitHandle = document.querySelector('#capture-split-handle');
  const detailPane = document.querySelector('#detail-pane');
  const exportPanel = document.querySelector('#export-config-panel');
  const renderPanel = document.querySelector('#render-studio-panel');
  const footerCaptureStudio = document.querySelector('#footer-capture-studio');
  const footerRenderStudio = document.querySelector('#footer-render-studio');
  const footerConfiguration = document.querySelector('#footer-configuration');
  const showHighlights = activeCaptureDetailSubtab === 'highlights';
  const showRender = activeCaptureDetailSubtab === 'render';
  const showConfiguration = !showHighlights && !showRender;

  // The left master-demo-queue list is only relevant while picking which
  // demo's highlights to look at — Render works off its own scanned take
  // list, and Configuration is settings, not something you cross-reference
  // against the queue. Both get the same full-width treatment Render
  // already had (a deliberate call, not a layout regression): only
  // Highlights keeps the master-queue pane visible alongside it.
  if (workspacePane) workspacePane.style.display = showHighlights ? 'flex' : 'none';
  if (splitHandle) splitHandle.style.display = showHighlights ? 'flex' : 'none';
  if (detailPane) detailPane.style.display = showHighlights ? 'block' : 'none';
  if (exportPanel) exportPanel.style.display = showConfiguration ? 'block' : 'none';
  if (renderPanel) renderPanel.style.display = showRender ? 'block' : 'none';
  if (footerCaptureStudio) footerCaptureStudio.style.display = showHighlights ? 'flex' : 'none';
  if (footerRenderStudio) footerRenderStudio.style.display = showRender ? 'flex' : 'none';
  if (footerConfiguration) footerConfiguration.style.display = showConfiguration ? 'flex' : 'none';

  document.querySelectorAll('.capture-detail-subtab-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.captureSubtab === activeCaptureDetailSubtab);
  });
}

export function setCaptureDetailSubtab(subtab) {
  activeCaptureDetailSubtab = subtab;
  applyCaptureDetailSubtabDisplay();
  announce();
}

/** Whether a top tab's page is switched off in this version (page_off.js). */
export const isPageOff = (button) => button?.getAttribute?.('aria-disabled') === 'true';

/** Shows the page of the top tab `navKey`, or nothing new when that page is switched
 *  off in this version, whoever asks. */
export function switchNavTab(navKey) {
  if (isPageOff(document.querySelector(`.nav-tab-btn[data-nav="${navKey}"]`))) return;
  const workspacePane = document.querySelector('#pane-workspace');
  const detailsPane = document.querySelector('#pane-details-config');
  const captureSubtabsBar = document.querySelector('#capture-detail-subtabs');
  const detailPane = document.querySelector('#detail-pane');
  const exportPanel = document.querySelector('#export-config-panel');
  const renderPanel = document.querySelector('#render-studio-panel');
  const auditorPane = document.querySelector('#pane-demo-auditor');
  const analyzerPane = document.querySelector('#pane-demo-analyzer');
  const hdPane = document.querySelector('#pane-hd-textures');
  const blenderPane = document.querySelector('#pane-blender');
  const overviewsPane = document.querySelector('#pane-overviews');
  const commandsPane = document.querySelector('#pane-commands');

  [workspacePane, detailsPane, captureSubtabsBar, detailPane, exportPanel, renderPanel, auditorPane, analyzerPane, hdPane, blenderPane, overviewsPane, commandsPane]
    .forEach((el) => { if (el) el.style.display = 'none'; });

  const footerCaptureStudio = document.querySelector('#footer-capture-studio');
  const footerRenderStudio = document.querySelector('#footer-render-studio');
  const footerConfiguration = document.querySelector('#footer-configuration');
  const footerDemoAuditor = document.querySelector('#footer-demo-auditor');
  const footerDemoAnalyzer = document.querySelector('#footer-demo-analyzer');
  const footerHdTextures = document.querySelector('#footer-hd-textures');
  const footerOverviews = document.querySelector('#footer-overviews');

  [footerCaptureStudio, footerRenderStudio, footerConfiguration, footerDemoAuditor, footerDemoAnalyzer, footerHdTextures, footerOverviews]
    .forEach((el) => { if (el) el.style.display = 'none'; });


  if (navKey === 'workspace') {
    if (detailsPane) detailsPane.style.display = 'flex';
    if (captureSubtabsBar) captureSubtabsBar.style.display = 'flex';
    // Owns workspacePane/detailPane/exportPanel/renderPanel
    // and the footer swap — Highlights/Render/Configuration are now all
    // subtabs of this one navKey, not separate top-level destinations.
    applyCaptureDetailSubtabDisplay();
  } else if (navKey === 'demo-auditor') {
    if (auditorPane) auditorPane.style.display = 'flex';
    if (footerDemoAuditor) footerDemoAuditor.style.display = 'flex';
  } else if (navKey === 'demo-analyzer') {
    if (analyzerPane) analyzerPane.style.display = 'flex';
    if (footerDemoAnalyzer) footerDemoAnalyzer.style.display = 'flex';
  } else if (navKey === 'hd-textures') {
    if (hdPane) hdPane.style.display = 'flex';
    if (footerHdTextures) footerHdTextures.style.display = 'flex';
  } else if (navKey === 'blender') {
    if (blenderPane) blenderPane.style.display = 'flex';
  } else if (navKey === 'overviews') {
    if (overviewsPane) overviewsPane.style.display = 'flex';
    if (footerOverviews) footerOverviews.style.display = 'flex';
    overviewsPane?.dispatchEvent(new CustomEvent('overviews-shown'));
  } else if (navKey === 'commands') {
    if (commandsPane) commandsPane.style.display = 'flex';
  }

  document.querySelectorAll('.nav-tab-btn').forEach((b) => {
    b.classList.toggle('active', b.dataset.nav === navKey);
  });
  announce();
}
