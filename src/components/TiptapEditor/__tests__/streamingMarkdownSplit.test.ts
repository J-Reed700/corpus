import { describe, expect, it } from 'vitest';

import { splitStreamingMarkdown } from '../streamingMarkdownSplit';
import { parseMarkdownBlocks } from '../viewer/markdownParser';

/** The parsed blocks without their line numbers, which count from the start of whatever was parsed. */
function blocksWithoutLines(markdown: string): unknown {
  return JSON.parse(JSON.stringify(parseMarkdownBlocks(markdown), (key, value: unknown) => (key === 'sourceLines' ? undefined : value)));
}

describe('splitStreamingMarkdown', () => {
  it('keeps single-block content in the tail without splitting', () => {
    expect(splitStreamingMarkdown('Just one paragraph streaming...')).toEqual({
      settled: [],
      tail: 'Just one paragraph streaming...',
    });
  });

  it('splits completed top-level paragraphs and headings from the trailing block', () => {
    const md = '# Heading\n\nFirst paragraph.\n\nSecond paragraph still writ';
    expect(splitStreamingMarkdown(md)).toEqual({
      settled: ['# Heading', 'First paragraph.'],
      tail: 'Second paragraph still writ',
    });
  });

  it('never splits inside an open fenced code block', () => {
    const md = 'Intro.\n\n```ts\nconst a = 1;\n\nconst b = 2;';
    expect(splitStreamingMarkdown(md)).toEqual({
      settled: ['Intro.'],
      tail: '```ts\nconst a = 1;\n\nconst b = 2;',
    });
  });

  it('settles a closed fenced code block once a new top-level block begins', () => {
    const md = 'Intro.\n\n```ts\nconst a = 1;\n\nconst b = 2;\n```\n\nSummary text';
    expect(splitStreamingMarkdown(md)).toEqual({
      settled: ['Intro.', '```ts\nconst a = 1;\n\nconst b = 2;\n```'],
      tail: 'Summary text',
    });
  });

  it('never splits inside a block math fence', () => {
    const md = 'Formula:\n\n$$\nx = 1\n\ny = 2\n$$\n\nAfter math';
    expect(splitStreamingMarkdown(md)).toEqual({
      settled: ['Formula:', '$$\nx = 1\n\ny = 2\n$$'],
      tail: 'After math',
    });
  });

  it('does not split loose lists, blockquotes, or tables', () => {
    const looseList = '- item 1\n\n- item 2\n\n  continued';
    expect(splitStreamingMarkdown(looseList)).toEqual({
      settled: [],
      tail: looseList,
    });

    const quote = '> line 1\n\n> line 2';
    expect(splitStreamingMarkdown(quote)).toEqual({
      settled: [],
      tail: quote,
    });

    const table = '| a | b |\n| - | - |\n\n| 1 | 2 |';
    expect(splitStreamingMarkdown(table)).toEqual({
      settled: [],
      tail: table,
    });
  });

  it('splits prose paragraphs containing operators, arrows, or numbers mid-line', () => {
    const md = 'First paragraph.\n\nUse a + b -> c (step 1. done) with x - y > 0.';
    expect(splitStreamingMarkdown(md)).toEqual({
      settled: ['First paragraph.'],
      tail: 'Use a + b -> c (step 1. done) with x - y > 0.',
    });
  });

  it('tracks 1-3 space indented backtick fences and ignores 4-space indented closing fences', () => {
    const indentedOpen = 'Intro.\n\n  ```ts\nconst a = 1;\n\nconst b = 2;';
    expect(splitStreamingMarkdown(indentedOpen)).toEqual({
      settled: ['Intro.'],
      tail: '  ```ts\nconst a = 1;\n\nconst b = 2;',
    });

    const fourSpaceClose = 'Intro.\n\n```md\n    ```\n\nStill inside fence';
    expect(splitStreamingMarkdown(fourSpaceClose)).toEqual({
      settled: ['Intro.'],
      tail: '```md\n    ```\n\nStill inside fence',
    });
  });

  it('never takes back a finished block as the answer arrives one character at a time', () => {
    const answer = [
      'Intro.', '1. First', '2. Second', '10) Tenth', '- Dash', '* Star', '+ Plus',
      '3. With code:', '   ```ts\n   const a = 1;\n\n   const b = 2;\n   ```', '4. Last',
      'After the list.', '[docs]: https://example.com', '100 apples.', '**Bold** end.',
    ].join('\n\n');
    let before: string[] = [];
    for (let end = 1; end <= answer.length; end += 1) {
      const { settled } = splitStreamingMarkdown(answer.slice(0, end));
      expect(settled.slice(0, before.length)).toEqual(before);
      before = settled;
    }
    expect(before).toHaveLength(3);
    expect(before[0]).toMatch(/^Intro\.[^]*const b = 2;\n {3}```\n\n4\. Last$/);
  });

  it('stays monotonic when a 2-3 space indented backtick line gains another backtick', () => {
    const answer = 'Paragraph.\n\n  ```foo`';
    let before: string[] = [];
    for (let end = 1; end <= answer.length; end += 1) {
      const { settled } = splitStreamingMarkdown(answer.slice(0, end));
      expect(settled.slice(0, before.length)).toEqual(before);
      before = settled;
    }
    expect(before).toEqual([]);
  });

  it.each([
    ['a fence on a numbered marker', '1. ```\n   npm install\n   ```\n\nSome text.\n\n```\nline one\n\nline two\n```\n\nThe end.'],
    ['a fence on nested markers', '- - ```sh\n    ls\n\n    pwd\n    ```\n\nAfter.\n\n```\na\n\nb\n```\n\nEnd.'],
    ['a fence deep inside a list', '- a\n  - b\n\n    ```\n    one\n\n    $$\n    ```\n\nAfter.\n\nEnd.'],
    ['a fence the list item ends without closing', '- item\n\n  ```\n  code\n\nAfter.\n\n```\na\n\nb\n```\n\nEnd.'],
    ['a closing fence written outside its list item', '1. ```\n   npm install\n```\n\nstill code\n\nmore code'],
    ['a fence indented less than the item text', '1. foo\n  ```\ncode\n\nmore\n  ```\n\nAfter.\n\nEnd.'],
    ['a tab-indented fence', '-\t```\n\tcode\n\n\tmore\n\t```\n\nAfter.\n\nEnd.'],
  ])('splits %s into blocks that parse as the whole does', (_name, markdown) => {
    const { settled, tail } = splitStreamingMarkdown(markdown);
    expect([...settled, tail].flatMap(blocksWithoutLines)).toEqual(blocksWithoutLines(markdown));
  });
});
