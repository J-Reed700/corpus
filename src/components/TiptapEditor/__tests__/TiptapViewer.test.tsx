import { fireEvent, render, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { filePiece, reply, said } from '@/tests/fixtures/replyFixtures';
import { drawReply } from '@/utils/chat/replyPieces';

import { textWithFormulas } from '../extensions/math';
import { StreamingMarkdownViewer, TiptapViewer } from '../TiptapViewer';

const first = drawReply(reply('First page ', 4, '.'));
const next = drawReply(reply('Next page ', 7, '.'));

describe('StreamingMarkdownViewer / TiptapViewer', () => {
  it('renders pure-React Markdown without mounting ProseMirror and preserves settled DOM across streaming end', () => {
    const firstParagraph = 'First settled paragraph with **bold** text.';
    const view = render(
      <StreamingMarkdownViewer
        content={`${firstParagraph}\n\nSecond paragraph still`}
        streaming
      />,
    );

    expect(view.container.querySelector('.ProseMirror')).toBeNull();
    expect(view.container.querySelector('.tiptap-viewer')).not.toBeNull();

    const initialFirstP = view.container.querySelectorAll('.tiptap-viewer > p')[0];
    expect(initialFirstP).toHaveTextContent('First settled paragraph with bold text.');

    // Append tokens to the active tail block — settled paragraph must keep its exact DOM node.
    view.rerender(
      <StreamingMarkdownViewer
        content={`${firstParagraph}\n\nSecond paragraph still streaming more tokens.`}
        streaming
      />,
    );
    const duringStreamFirstP = view.container.querySelectorAll('.tiptap-viewer > p')[0];
    expect(duringStreamFirstP).toBe(initialFirstP);

    // Flip streaming true -> false — neither settled nor tail block tears down/remounts.
    const tailBeforeFinish = view.container.querySelectorAll('.tiptap-viewer > p')[1];
    view.rerender(
      <StreamingMarkdownViewer
        content={`${firstParagraph}\n\nSecond paragraph still streaming more tokens.`}
        streaming={false}
      />,
    );
    const paragraphsAfterFinish = view.container.querySelectorAll('.tiptap-viewer > p');
    expect(paragraphsAfterFinish[0]).toBe(initialFirstP);
    expect(paragraphsAfterFinish[1]).toBe(tailBeforeFinish);
  });

  it('updates content and toggles evidence cleanly across rerenders', () => {
    const view = render(<TiptapViewer content={first.markdown} marks={first.numbers} citationNumbers={[4]} />);
    expect(view.container).toHaveTextContent('First page');
    expect(view.container.querySelector('[data-cite="4"]')).not.toBeNull();

    view.rerender(<TiptapViewer content={next.markdown} marks={next.numbers} citationNumbers={[7]} showEvidence={false} />);
    expect(view.container).toHaveTextContent('Next page');
    expect(view.container.querySelector('.citation-hidden')).not.toBeNull();
    expect(view.container.querySelector('[data-cite="7"]')).toBeNull();

    view.rerender(<TiptapViewer content={next.markdown} marks={next.numbers} citationNumbers={[7]} />);
    expect(view.container.querySelector('[data-cite="7"]')).not.toBeNull();

    view.unmount();
    const remounted = render(<TiptapViewer content="Returned to the lesson." />);
    expect(remounted.container).toHaveTextContent('Returned to the lesson.');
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

  it('renders callouts, task lists, tables, math, wikilinks, and code refs safely', () => {
    const onWikilinkClick = vi.fn();
    const drawn = drawReply([said('Check '), filePiece(1, 'src/main.rs', 3, 6), said(' and [[Study Notes]].')], true);
    const markdown = [
      '# Overview',
      '',
      '> [!WARNING]',
      '> Verify assumptions before shipping.',
      '',
      '- [x] Completed step',
      '- [ ] Pending step',
      '',
      '| Metric | Value |',
      '| --- | ---: |',
      '| Latency | 8ms |',
      '',
      'Inline math $\\pi r^2$ and safe [docs](https://example.com) plus [bad](javascript:alert(1)).',
      '',
      drawn.markdown,
    ].join('\n');

    const view = render(
      <TiptapViewer
        content={markdown}
        onWikilinkClick={onWikilinkClick}
        codeRefs
        files={drawn.files}
      />,
    );

    expect(view.container.querySelector('h1')).toHaveTextContent('Overview');
    expect(view.container.querySelector('blockquote.callout-alert.callout-warning')).not.toBeNull();
    expect(view.container.querySelector('ul[data-type="taskList"]')).not.toBeNull();
    expect(view.container.querySelectorAll('li[data-type="taskItem"][data-checked="true"]')).toHaveLength(1);
    expect(view.container.querySelectorAll('li[data-type="taskItem"][data-checked="false"]')).toHaveLength(1);
    expect(view.container.querySelector('table td:last-child')).toHaveStyle({ textAlign: 'right' });
    expect(view.container.querySelector('[data-type="inline-math"] .katex')).not.toBeNull();
    expect(textWithFormulas(view.container)).toContain('$\\pi r^2$');
    expect(view.container.querySelector('a[href="https://example.com"]')).not.toBeNull();
    expect(view.container.querySelector('a[href^="javascript:"]')).toBeNull();
    expect(view.container).toHaveTextContent('bad');

    const codeRef = view.container.querySelector('[data-code-ref="src/main.rs"]');
    expect(codeRef).toHaveAttribute('data-code-ref-start', '3');
    expect(codeRef).toHaveAttribute('data-code-ref-end', '6');

    const wikilink = view.container.querySelector<HTMLElement>('[data-wikilink-decoration="Study Notes"]');
    expect(wikilink).not.toBeNull();
    fireEvent.click(wikilink!);
    expect(onWikilinkClick).toHaveBeenCalledExactlyOnceWith('Study Notes');
  });

  it('keeps table cells and line breaks apart in text taken from an answer with a formula', () => {
    const view = render(<TiptapViewer content={'| Algorithm | Cost |\n|---|---|\n| Merge sort | $n$ |\n\nOne  \ntwo.'} />);
    expect(textWithFormulas(view.container)).toBe('Algorithm\tCost\nMerge sort\t$n$\nOne\ntwo.\n');
  });

  it('names each task box and leaves a plain item among tasks as it is', () => {
    const view = render(<TiptapViewer content={'- [x] Task\n- Note'} />);
    expect(view.getByRole('checkbox', { name: 'Done' })).toBeChecked();
    expect(view.container.querySelectorAll('li:not([data-type])')).toHaveLength(1);
  });

  it('copies citations and curly quotes cleanly without duplicating visible glyphs', () => {
    const drawn = drawReply([
      said('She wrote '),
      { type: 'quoted', text: 'Tea is hot.' },
      said(' '),
      { type: 'reference', reference: { written: '[s3]', kind: 'source', number: 3 } },
      said(' and '),
      { type: 'reference', reference: { written: '[s9]', kind: 'source', number: 9 } },
      said('.'),
    ]);
    const view = render(<TiptapViewer content={drawn.markdown} marks={drawn.numbers} citationNumbers={[3]} />);
    const viewerEl = view.container.querySelector<HTMLElement>('.tiptap-viewer')!;
    const range = document.createRange();
    range.selectNodeContents(viewerEl);
    const selection = window.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);

    const setData = vi.fn();
    fireEvent.copy(viewerEl, { clipboardData: { setData } });
    expect(setData).toHaveBeenCalledWith('text/plain', 'She wrote \u201cTea is hot.\u201d [3] and [9].');
    const html = setData.mock.calls.find(([type]) => type === 'text/html')?.[1] as string;
    const pasted = document.createElement('div');
    pasted.innerHTML = html;
    expect(pasted.querySelector('p')).not.toBeNull();
    expect(pasted.textContent).toBe('She wrote \u201cTea is hot.\u201d [3] and [9].');
    selection.removeAllRanges();
  });

  it('copies formulas as written and leaves the code block buttons out', () => {
    const view = render(<TiptapViewer content={'Area $\\pi r^2$ in **code**:\n\n```python\narea = 3\n```'} />);
    const viewerEl = view.container.querySelector<HTMLElement>('.tiptap-viewer')!;
    const selection = window.getSelection()!;
    selection.selectAllChildren(viewerEl);
    const setData = vi.fn();
    fireEvent.copy(viewerEl, { clipboardData: { setData } });
    const copied = new Map(setData.mock.calls as [string, string][]);
    expect(copied.get('text/plain')).toContain('Area $\\pi r^2$ in code:');
    expect(copied.get('text/plain')).not.toMatch(/Copy|Wrap|python/);
    expect(copied.get('text/html')).toContain('<strong>code</strong>');
    expect(copied.get('text/html')).toContain('data-latex');
    expect(copied.get('text/html')).not.toMatch(/<button|katex/);
    selection.removeAllRanges();
  });

  it('does not take a file name for a web address', () => {
    const view = render(<TiptapViewer content="Open README.md, then main.rs and https://example.com." />);
    expect(view.container.querySelector('a')).toBeNull();
  });

  it('links to an address defined inside a list', () => {
    const view = render(<TiptapViewer content={'See [the docs][1].\n\nMore text.\n\n- Sources\n\n  - [1]: https://example.com/docs'} />);
    expect(view.container.querySelector('a')).toHaveAttribute('href', 'https://example.com/docs');
  });

  it('keeps incremental chunking active when code fences contain [key]: lines and updates file revisions', () => {
    const firstParagraph = 'Intro settled paragraph.';
    const codeBlock = '```ts\nconst map = {\n  [key]: value,\n};\n```';
    const view = render(
      <StreamingMarkdownViewer
        content={`${firstParagraph}\n\n${codeBlock}\n\nTrailing`}
        streaming
      />,
    );
    const introP = view.container.querySelectorAll('.tiptap-viewer > p')[0];

    view.rerender(
      <StreamingMarkdownViewer
        content={`${firstParagraph}\n\n${codeBlock}\n\nTrailing text appended.`}
        streaming
      />,
    );
    expect(view.container.querySelectorAll('.tiptap-viewer > p')[0]).toBe(introP);

    const drawn = drawReply([said('See '), filePiece(1, 'src/a.rs', 1, 2)], true);
    const rev1 = { at: 'atCommit' as const, commit: 'aaa111', path: 'src/a.rs' };
    const rev2 = { at: 'atCommit' as const, commit: 'bbb222', path: 'src/a.rs' };
    const fileView = render(
      <TiptapViewer
        content={drawn.markdown}
        codeRefs
        files={[{ ...drawn.files[0]!, revision: rev1 }]}
      />,
    );
    expect(
      JSON.parse(fileView.container.querySelector('[data-code-ref="src/a.rs"]')?.getAttribute('data-code-ref-revision') ?? 'null'),
    ).toEqual(rev1);

    fileView.rerender(
      <TiptapViewer
        content={drawn.markdown}
        codeRefs
        files={[{ ...drawn.files[0]!, revision: rev2 }]}
      />,
    );
    expect(
      JSON.parse(fileView.container.querySelector('[data-code-ref="src/a.rs"]')?.getAttribute('data-code-ref-revision') ?? 'null'),
    ).toEqual(rev2);
  });
});
