// When the backend is told that a batch's marks are in the project's file.
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ batchMarksSaved: vi.fn(async () => {}) }));
const { batchMarksSaved } = await import('./ipc_bridge.js');
const { batchMarkedInProject, projectLeft, projectSavedWith, settleBatchMarks, watchProjectState } = await import('./batch_marks.js');

let project;
beforeEach(() => {
  watchProjectState(() => project);
  project = { changes: 0, saved: true };
  projectLeft();
  batchMarksSaved.mockClear();
});
const settled = () => batchMarksSaved.mock.calls.flatMap(([ids]) => ids);

describe('a batch marked in the open project', () => {
  it('is settled by the save that holds its marks, not by one that began before them', () => {
    project = { changes: 4, saved: false };
    batchMarkedInProject('session_a');
    expect(settled()).toEqual([]);
    projectSavedWith(3); // this save's text was made before the marks
    expect(settled()).toEqual([]);
    projectSavedWith(4);
    projectSavedWith(5);
    expect(settled()).toEqual(['session_a']);
  });

  it('and marked once more waits for the save with the later marks', () => {
    project = { changes: 4, saved: false };
    batchMarkedInProject('session_a');
    project = { changes: 6, saved: false };
    batchMarkedInProject('session_a');
    projectSavedWith(5);
    expect(settled()).toEqual([]);
    projectSavedWith(6);
    expect(settled()).toEqual(['session_a']);
  });

  it('is settled at once when the file already has everything', () => {
    project = { changes: 4, saved: true };
    batchMarkedInProject('session_a');
    expect(settled()).toEqual(['session_a']);
  });

  it('is settled when the project goes without a save', () => {
    project = { changes: 1, saved: false };
    batchMarkedInProject('session_a');
    project = { changes: 2, saved: false };
    batchMarkedInProject('session_b');
    projectLeft();
    expect(batchMarksSaved.mock.calls).toEqual([[['session_a', 'session_b']]]);
  });
});

it('tells the backend nothing when there is nothing to tell', () => {
  projectLeft();
  projectSavedWith(9);
  settleBatchMarks([]);
  batchMarkedInProject(undefined);
  expect(batchMarksSaved).not.toHaveBeenCalled();
});
