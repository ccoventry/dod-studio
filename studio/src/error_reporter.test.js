import { describe, it, expect, vi, beforeAll } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
// toast.js's closing flag (#2012), as close_guard.js sets it.
const closing = vi.hoisted(() => ({ on: false }));
vi.mock('./toast.js', () => ({ showToast: vi.fn(), isClosing: () => closing.on }));
const setClosing = (on) => { closing.on = on; };

const { initErrorReporter } = await import('./error_reporter.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

// The rejection seen when Studio closes mid-call (#2012).
const TEARDOWN = 'runtime error: failed to send message to the webview';
const handlers = {};

beforeAll(() => {
  vi.stubGlobal('window', { addEventListener: (type, fn) => { handlers[type] = fn; } });
  vi.spyOn(console, 'error').mockImplementation(() => {});
  initErrorReporter();
});

describe('error reporter', () => {
  it('shows a toast and logs an uncaught rejection', () => {
    handlers.unhandledrejection({ reason: new Error('boom') });
    expect(showToast).toHaveBeenCalledTimes(1);
    expect(logFrontendEvent).toHaveBeenLastCalledWith(expect.stringContaining('Uncaught promise rejection: boom'));
  });

  it('while Studio closes, logs an uncaught rejection as a close-time one but shows no toast (#2012)', () => {
    showToast.mockClear();
    logFrontendEvent.mockClear();
    setClosing(true);
    handlers.unhandledrejection({ reason: TEARDOWN });
    expect(logFrontendEvent).toHaveBeenCalledWith(
      STRINGS.ERROR_REPORTER.uncaughtWhileClosingLog('promise rejection', TEARDOWN, STRINGS.ERROR_REPORTER.NOT_AN_ERROR_OBJECT),
    );
    expect(logFrontendEvent.mock.calls[0][0]).toContain('while Studio was closing');
    expect(showToast).not.toHaveBeenCalled();
    setClosing(false);
  });

  it('shows toasts again once a failed close clears the flag', () => {
    showToast.mockClear();
    setClosing(true);
    setClosing(false);
    handlers.error({ error: new Error('after the close failed') });
    expect(showToast).toHaveBeenCalledTimes(1);
  });
});
