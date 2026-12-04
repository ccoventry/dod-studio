import { describe, it, expect } from 'vitest';
import { isCancelledDownload, downloadErrorText } from './map_download_error.js';

describe('a map download error (#1650)', () => {
  it('is a cancel only when the backend says so', () => {
    expect(isCancelledDownload({ message: 'download cancelled', cancelled: true })).toBe(true);
    expect(isCancelledDownload({ message: 'mirror stalled', cancelled: false })).toBe(false);
    expect(isCancelledDownload('cancelled')).toBe(false);
    expect(isCancelledDownload(null)).toBe(false);
    expect(isCancelledDownload(undefined)).toBe(false);
  });

  it('shows the message, or the plain text of an IPC failure', () => {
    expect(downloadErrorText({ message: 'x served build 1', cancelled: false })).toBe('x served build 1');
    expect(downloadErrorText('ipc broke')).toBe('ipc broke');
  });
});
