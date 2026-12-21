import { describe, it, expect, vi, beforeAll } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { initErrorReporter, setClosing } = await import('./error_reporter.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');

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

  it('while Studio closes, logs an uncaught rejection but shows no toast (#2012)', () => {
    showToast.mockClear();
    logFrontendEvent.mockClear();
    setClosing(true);
    handlers.unhandledrejection({ reason: TEARDOWN });
    expect(logFrontendEvent).toHaveBeenCalledWith(expect.stringContaining(TEARDOWN));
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
