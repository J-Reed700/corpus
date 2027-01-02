import { act, render, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { reply } from '@/tests/fixtures/replyFixtures';
import { drawReply } from '@/utils/chat/replyPieces';

import { TiptapViewer } from '../TiptapViewer';

import type { Editor } from '@tiptap/react';

const captured = vi.hoisted(() => ({ editor: null as Editor | null }));
vi.mock('@tiptap/react', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@tiptap/react')>();
  return {
    ...actual,
    useEditor: (...args: Parameters<typeof actual.useEditor>) => {
      const editor = actual.useEditor(...args);
      captured.editor = editor;
      return editor;
    },
  };
});

const first = drawReply(reply('First page ', 4, '.'));
const next = drawReply(reply('Next page ', 7, '.'));

describe('TiptapViewer lifecycle', () => {
  it('waits for a replacement editor when content changes after teardown', async () => {
    const view = render(<TiptapViewer content={first.markdown} marks={first.numbers} citationNumbers={[4]} />);
    await waitFor(() => expect(view.container).toHaveTextContent('First page'));
    const previous = captured.editor!;
    act(() => previous.destroy());
    expect(previous.isDestroyed).toBe(true);

    view.rerender(<TiptapViewer content={next.markdown} marks={next.numbers} citationNumbers={[7]} showEvidence={false} />);
    await waitFor(() => {
      expect(captured.editor).not.toBe(previous);
      expect(view.container).toHaveTextContent('Next page');
      expect(view.container.querySelector('.citation-hidden')).not.toBeNull();
    });

    view.rerender(<TiptapViewer content={next.markdown} marks={next.numbers} citationNumbers={[7]} />);
    await waitFor(() => expect(view.container.querySelector('[data-cite="7"]')).not.toBeNull());
    view.unmount();
    const remounted = render(<TiptapViewer content="Returned to the lesson." />);
    await waitFor(() => expect(remounted.container).toHaveTextContent('Returned to the lesson.'));
  });

  it.each<[boolean, string | null]>([
    [false, null],
    [true, '0'],
  ])('passes claimsActivatable=%s to the claims drawn on the first render', async (claimsActivatable, tabIndex) => {
    const sentence = 'Canopy cover lowers air temperature across the pooled studies.';
    const view = render(
      <TiptapViewer content={sentence} claims={[{ sentence, verdict: 'supported' }]} claimsActivatable={claimsActivatable} />,
    );
    await waitFor(() => expect(view.container.querySelector('[data-claim="0"]')).not.toBeNull());
    expect(view.container.querySelector('[data-claim="0"]')?.getAttribute('tabindex')).toBe(tabIndex);
  });

  it('keeps settled blocks mounted without tear-down when streaming transitions from true to false', async () => {
    const content = 'First settled paragraph.\n\nSecond settled paragraph.\n\nStreaming tail text';
    const view = render(<TiptapViewer content={content} streaming />);

    await waitFor(() => expect(view.container).toHaveTextContent('First settled paragraph.'));
    const settledParagraphsBefore = Array.from(view.container.querySelectorAll('.tiptap-viewer-stream .ProseMirror p'));
    expect(settledParagraphsBefore.length).toBeGreaterThanOrEqual(2);
    const firstParagraphNode = settledParagraphsBefore[0]!;
    expect(firstParagraphNode.textContent).toBe('First settled paragraph.');

    view.rerender(<TiptapViewer content={content} streaming={false} />);

    await waitFor(() => expect(view.container).toHaveTextContent('Streaming tail text'));
    const settledParagraphsAfter = Array.from(view.container.querySelectorAll('.tiptap-viewer-stream .ProseMirror p'));
    expect(settledParagraphsAfter[0]).toBe(firstParagraphNode);
  });
});
