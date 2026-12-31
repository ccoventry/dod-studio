import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

const read = (file) => readFileSync(new URL(`./${file}`, import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

/** Every selector of a stylesheet, those inside @media too. */
function selectors(css) {
  return [...css.matchAll(/([^{}]+)\{/g)]
    .flatMap((m) => m[1].split(/,(?![^(]*\))/)) // not the commas in :is(a, b)
    .map((s) => s.trim())
    .filter((s) => s && !s.startsWith('@'));
}

// With the new look off, none of its stylesheets may paint anything: its classes
// (`shell-…`, `page-…`, and each page's own) are only in the page while it is on, and every rule on
// something of today's is under `new-ui`. The switch's own row is the one exception.
describe('the new look’s stylesheets touch nothing while it is off', () => {
  it('tokens.css sets everything under :root.new-ui', () => {
    expect([...new Set(selectors(read('tokens.css')))]).toEqual([':root.new-ui']);
  });

  it('new_ui.css', () => {
    const loose = selectors(read('new_ui.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.shell-/.test(s));
    expect(loose).toEqual(['#new-ui-row .setting-switch']);
  });

  it('pop_ups.css', () => {
    expect(selectors(read('pop_ups.css')).filter((s) => !/^html\.new-ui /.test(s))).toEqual([]);
  });

  it('demos_page.css', () => {
    const loose = selectors(read('demos_page.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.(demos-|demo-card)/.test(s));
    expect(loose).toEqual([]);
  });

  it('clips_page.css', () => {
    const loose = selectors(read('clips_page.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.clips?-/.test(s));
    expect(loose).toEqual([]);
  });

  it.each([
    ['highlights_side.css', /^\.highlights-/],
    ['page_cards.css', /^\.page-(card|row|link)/],
    ['settings_page.css', /^\.settings-(page|nav|body)/],
    ['setup_page.css', /^\.setup-page/],
    ['help_page.css', /^\.help-(page|moved)/],
  ])('%s', (file, own) => {
    const loose = selectors(read(file)).filter((s) => !/^html\.new-ui\b/.test(s) && !own.test(s));
    expect(loose).toEqual([]);
  });
});

// WCAG's contrast of two `#rrggbb` colours.
function contrast(...colours) {
  const [light, dark] = colours.map((hex) => {
    const [r, g, b] = hex.match(/[0-9a-f]{2}/gi).map((pair) => parseInt(pair, 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }).sort((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}

it('its scroll bars are dark (part of #2273)', () => {
  expect(read('tokens.css').split(':root.new-ui {')[1].split('}')[0]).toContain('color-scheme: dark;');
});

it('a zero and a slash can be read in both looks, each in its own grey (part of #2273)', () => {
  const rule = (file, selector) => read(file).split(`${selector} {`)[1].split('}')[0];
  expect(rule('styles.css', '#master-demo-table .count-slash')).toContain('color: var(--text-muted);');
  expect(rule('demos_page.css', '.demo-card-who > [role="img"],\n.demos-tick-marks')).toContain('--text-muted: var(--text-faint);');
});

const token = (name) => read('tokens.css').match(new RegExp(`--${name}: (#[0-9a-f]{6});`))[1];

it('a bar that fills stands out from its track, in every colour one has', () => {
  const track = token('panel-raised');
  // The block sliding over a running step's share is the colour at 0.6 (styles.css).
  const sliding = (fill) => fill.replace(/[0-9a-f]{2}/gi, (pair, at) => Math.round(parseInt(pair, 16) * 0.6 + parseInt(track.slice(at, at + 2), 16) * 0.4).toString(16).padStart(2, '0'));
  ['accent', 'status-captured', 'status-rendered'].forEach((name) => {
    [token(name), sliding(token(name))].forEach((fill) => expect(contrast(fill, track), name).toBeGreaterThanOrEqual(3));
  });
});

describe('a main button of the new look', () => {
  it.each(['button', 'button-hover'])('--%s: its words can be read, and it and its focus ring stand out', (name) => {
    const fill = token(name);
    expect(contrast(fill, token('button-ink'))).toBeGreaterThanOrEqual(4.5);
    ['bg', 'panel', 'accent'].forEach((beside) => expect(contrast(fill, token(beside)), beside).toBeGreaterThanOrEqual(3));
    // Not a switch that is on.
    expect(contrast(fill, token('on'))).toBeGreaterThanOrEqual(2.5);
  });

  it('can be read while it can\'t be pressed', () => {
    ['bg', 'panel'].forEach((beside) => expect(contrast(token('text-faint'), token(beside)), beside).toBeGreaterThanOrEqual(4.5));
  });

  it('is as grey on the yellow banner and on Clips', () => {
    const rule = (file, selector) => read(file).split(`${selector} {`)[1].split('}')[0];
    expect(rule('new_ui.css', '.analyzer-warning-banner button.primary-btn:disabled')).toContain('background: var(--panel);');
    ['.clips-run > .clips-run-btn[aria-disabled="true"]', '.clips-strip-again:disabled'].forEach((selector) => {
      expect(rule('clips_page.css', selector)).toMatch(/background: transparent;[^}]*color: var\(--text-faint\);/);
    });
  });

  it.each([
    ['new_ui.css', 'html.new-ui button.primary-btn'],
    // Grey with nothing to review too.
    ['demos_page.css', 'html.new-ui .demos-review-row #review-highlights-btn', ':hover:not(:disabled, .is-empty)', ':is(:disabled, .is-empty)'],
    ['pop_ups.css', 'html.new-ui #update-modal :is(#download-install-update-btn:not(:has(+ #restart-to-apply-btn:not([style*="none"]))), #restart-to-apply-btn)'],
  ])('%s paints it so, under the pointer and when it can\'t be pressed too', (file, button, hover = ':hover:not(:disabled)', off = ':disabled') => {
    const rule = (state) => read(file).split(`${button}${state} {`)[1].split('}')[0];
    expect(rule('')).toContain('background: var(--button);');
    expect(rule('')).toMatch(/[^-]color: var\(--button-ink\);/);
    expect(rule(hover)).toContain('background: var(--button-hover);');
    expect(rule(hover)).toContain('var(--button-line)');
    expect(rule(off)).toContain('background: transparent;');
    expect(rule(off)).toMatch(/[^-]color: var\(--text-faint\);\s+opacity: 1;/);
  });
});
