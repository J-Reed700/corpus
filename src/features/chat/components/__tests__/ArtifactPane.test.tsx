import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useReaderStore } from '@/features/reading';
import { ARTIFACT_DEFAULT_WIDTH, useArtifactStore } from '@/shared/artifacts/artifactStore';

import { ArtifactPane } from '../ArtifactPane';

describe('ArtifactPane', () => {
  beforeEach(() => {
    localStorage.clear();
    useArtifactStore.setState({ artifact: null, width: ARTIFACT_DEFAULT_WIDTH, paneCount: 0 });
    useReaderStore.getState().close();
  });

  it('renders numbered lines, copies code, toggles wrap, and closes on Escape', () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });

    render(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c1" />);
    expect(useArtifactStore.getState().paneCount).toBe(1);
    expect(screen.queryByLabelText('Artifact inspector')).not.toBeInTheDocument();

    act(() => {
      useArtifactStore.getState().open({
        code: 'fn main() {\n  println!("hi");\n}',
        language: 'rust',
      });
    });

    expect(screen.getByLabelText('Artifact inspector')).toBeInTheDocument();
    expect(screen.getByText('Rust snippet')).toBeInTheDocument();
    expect(screen.getByText('3 lines')).toBeInTheDocument();

    const wrapBtn = screen.getByRole('button', { name: 'Toggle line wrap' });
    expect(wrapBtn).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(wrapBtn);
    expect(wrapBtn).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(screen.getByRole('button', { name: 'Copy artifact' }));
    expect(writeText).toHaveBeenCalledWith('fn main() {\n  println!("hi");\n}');

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByLabelText('Artifact inspector')).not.toBeInTheDocument();
  });

  it('sanitizes SVG previews and lets the user switch between Preview and Code', () => {
    render(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c1" />);
    act(() => {
      useArtifactStore.getState().open({
        code: '<svg viewBox="0 0 10 10" onload="alert(1)"><script>alert(2)</script><circle cx="5" cy="5" r="4"/></svg>',
        language: 'svg',
      });
    });

    const pane = screen.getByLabelText('Artifact inspector');
    expect(pane.querySelector('svg circle')).not.toBeNull();
    expect(pane.querySelector('script')).toBeNull();
    expect(pane.querySelector('svg')?.hasAttribute('onload')).toBe(false);

    fireEvent.click(screen.getByRole('tab', { name: 'Code' }));
    expect(screen.getByText(/circle cx="5"/)).toBeInTheDocument();
  });

  it('closes when the conversation resets', () => {
    const { rerender } = render(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c1" />);
    act(() => {
      useArtifactStore.getState().open({ code: 'SELECT 1;', language: 'sql' });
    });
    expect(screen.getByLabelText('Artifact inspector')).toBeInTheDocument();

    rerender(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c2" />);
    expect(screen.queryByLabelText('Artifact inspector')).not.toBeInTheDocument();
  });
});
