import { render, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { TextViewer } from '../TextViewer';

describe('TextViewer (CodeMirror 6)', () => {
  it('renders code lines with line numbers and .sourcework-line hooks for PassageHighlighter', async () => {
    const { container, rerender } = render(
      <TextViewer content={'const alpha = 1;\nconst beta = 2;\n'} language="typescript" />,
    );

    await waitFor(() => {
      const lines = container.querySelectorAll('.cm-line.sourcework-line');
      expect(lines.length).toBeGreaterThanOrEqual(2);
    });
    expect(container.querySelector('.cm-lineNumbers')).not.toBeNull();
    expect(container.textContent).toContain('const alpha = 1;');
    expect(container.textContent).toContain('const beta = 2;');

    rerender(<TextViewer content="updated line" language="text" />);
    await waitFor(() => {
      expect(container.textContent).toContain('updated line');
      expect(container.textContent).not.toContain('const alpha = 1;');
    });
  });
});
