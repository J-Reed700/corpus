import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useReaderStore } from '@/features/reading';
import { ARTIFACT_DEFAULT_WIDTH, useArtifactStore } from '@/shared/artifacts/artifactStore';
import { useToastStore } from '@/stores/toastStore';
import type { SourceWithMetadata } from '@/types/domain/conversation';

import { ArtifactPane } from '../ArtifactPane';

const CITATION: SourceWithMetadata = {
  documentId: 'document-1',
  chunkId: 'chunk-1',
  fileName: 'Source 1.md',
  filePath: '/vault/source-1.md',
  mimeType: 'text/markdown',
  category: 'note',
  content: 'Passage 1',
  score: 0.5,
  fileSizeBytes: 1024,
  modifiedAt: '2026-09-19T00:00:00.000Z',
  citationId: 1,
};

describe('ArtifactPane', () => {
  beforeEach(() => {
    localStorage.clear();
    useArtifactStore.setState({ artifact: null, width: ARTIFACT_DEFAULT_WIDTH, paneCount: 0 });
    useReaderStore.getState().close();
    useToastStore.setState({ toasts: [] });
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

    // As an image, so that a <style> in it cannot restyle the app.
    const source = decodeURIComponent(screen.getByRole('img', { name: 'SVG graphic' }).getAttribute('src')!);
    expect(source).toContain('<circle');
    expect(source).not.toMatch(/script|onload/);

    fireEvent.click(screen.getByRole('tab', { name: 'Code' }));
    expect(screen.getByText(/circle cx="5"/)).toBeInTheDocument();
  });

  it('gives way to a source opened after it, and replaces one opened before it', () => {
    render(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c1" />);
    const openArtifact = () => act(() => { useArtifactStore.getState().open({ code: 'SELECT 1;', language: 'sql' }); });
    const openSource = () => act(() => {
      useReaderStore.getState().open('message-1', [CITATION], 0);
    });

    openArtifact();
    openSource();
    expect(screen.queryByLabelText('Artifact inspector')).not.toBeInTheDocument();
    expect(useReaderStore.getState().session).not.toBeNull();

    openArtifact();
    expect(screen.getByLabelText('Artifact inspector')).toBeInTheDocument();
    expect(useReaderStore.getState().session).toBeNull();
  });

  it('says so when the code could not be copied', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true });
    render(<ArtifactPane rowWidth={1280} availableWidth={1020} resetKey="c1" />);
    act(() => { useArtifactStore.getState().open({ code: 'SELECT 1;', language: 'sql' }); });
    fireEvent.click(screen.getByRole('button', { name: 'Copy artifact' }));
    await waitFor(() => expect(useToastStore.getState().toasts).toEqual([
      expect.objectContaining({ type: 'error', title: "Couldn't copy the code" }),
    ]));
    expect(screen.getByRole('button', { name: 'Copy artifact' })).toBeInTheDocument();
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
