import { describe, expect, it } from 'vitest';

import {
  CHAT_DEFAULT,
  CHAT_MIN,
  computeExplorerPaneWidths,
  TREE_DEFAULT,
  TREE_MIN,
  VIEWER_MIN,
} from '@/features/explorer/hooks/useExplorerLayout';

describe('computeExplorerPaneWidths', () => {
  it('keeps preferred widths when the row has ample room', () => {
    const result = computeExplorerPaneWidths({
      rowWidth: 1600,
      treeWidth: 300,
      chatWidth: 440,
      treeHidden: false,
    });
    expect(result).toEqual({
      room: 1600 - VIEWER_MIN,
      treeFloor: TREE_MIN,
      chatFloorForTree: CHAT_MIN,
      tree: 300,
    });
  });

  it('shrinks tree and chat floors gracefully in a narrow window without starving the viewer', () => {
    const result = computeExplorerPaneWidths({
      rowWidth: 732,
      treeWidth: TREE_DEFAULT,
      chatWidth: CHAT_DEFAULT,
      treeHidden: false,
    });
    expect(result.room).toBe(412);
    expect(result.treeFloor).toBeLessThan(TREE_MIN);
    expect(result.treeFloor).toBeGreaterThanOrEqual(120);
    expect(result.chatFloorForTree).toBeLessThan(CHAT_MIN);
    expect(result.chatFloorForTree).toBeGreaterThanOrEqual(220);
    expect(result.tree + result.chatFloorForTree).toBeLessThanOrEqual(result.room);
  });

  it('collapses tree width and floor to zero when the tree is hidden', () => {
    const result = computeExplorerPaneWidths({
      rowWidth: 900,
      treeWidth: TREE_DEFAULT,
      chatWidth: CHAT_DEFAULT,
      treeHidden: true,
    });
    expect(result.tree).toBe(0);
    expect(result.treeFloor).toBe(0);
    expect(result.chatFloorForTree).toBe(CHAT_MIN);
  });

  it('uses preferred tree width before the row has been measured', () => {
    const result = computeExplorerPaneWidths({
      rowWidth: 0,
      treeWidth: 280,
      chatWidth: CHAT_DEFAULT,
      treeHidden: false,
    });
    expect(result.tree).toBe(280);
    expect(result.room).toBe(0);
  });
});
