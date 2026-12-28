// The setup card's line for a folder step names the drive the folder's files
// land on: a capture folder on G: linked to F: is free on F: (#2419).
import { describe, it, expect } from 'vitest';
import { doneSummary } from './setup_card.js';

describe("the setup card's folder line", () => {
  it('names the drive behind a junction, not the one holding it', () => {
    const snapshot = { targetDrives: [{ path: 'G:\\Captures', drive: 'F:\\', freeBytes: 518 * 1024 ** 3 }] };
    expect(doneSummary('captures', snapshot)).toContain('518 GB free on F:');
    expect(doneSummary('captures', snapshot)).not.toContain('on G:');
  });

  it("names the path's own drive when the backend gave none", () => {
    const snapshot = { renderExportDirs: [{ path: 'E:\\Clips', freeBytes: 2 * 1024 ** 3 }] };
    expect(doneSummary('renders', snapshot)).toContain('2.0 GB free on E:');
  });
});
