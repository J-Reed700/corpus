import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';

import {
  AudioViewer,
  audioViewerPropsFromSource,
  parseSectionStartMs,
} from '@/features/reading/components/viewers/AudioViewer';

const { readFileBytes } = vi.hoisted(() => ({
  readFileBytes: vi.fn(),
}));

// The global setup mocks `@tauri-apps/api/core` as `{ invoke }` only, so
// `convertFileSrc` is otherwise undefined here.
vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `tauri://localhost${path}`,
}));

vi.mock('@/lib/api/api', () => {
  const api = { readFileBytes };
  return { VaultAPI: api, default: api };
});

const SCOPED_AUDIO = '/Users/test/.sourcework/files/abc/standup.m4a';

beforeEach(() => {
  vi.clearAllMocks();
  (window as { __TAURI_INTERNALS__?: { convertFileSrc?: (path: string) => string } }).__TAURI_INTERNALS__ = {
    convertFileSrc: (path: string) => `tauri://localhost${path}`,
  };
  readFileBytes.mockResolvedValue({ ok: true, data: new Uint8Array([0, 1, 2, 3]) });
});

afterEach(() => {
  cleanup();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

function audioElement(container: HTMLElement): HTMLAudioElement {
  const audio = container.querySelector('audio');
  if (!audio) throw new Error('no audio element rendered');
  return audio;
}

describe('AudioViewer', () => {
  it('renders an audio element pointing at the converted path for scoped files', () => {
    const { container } = render(<AudioViewer filePath={SCOPED_AUDIO} />);

    const audio = audioElement(container);
    expect(audio.getAttribute('src')).toBe(`tauri://localhost${SCOPED_AUDIO}`);
    expect(readFileBytes).not.toHaveBeenCalled();
  });

  it('loads unscoped local audio via IPC readFileBytes and revokes its object URL on unmount', async () => {
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:ipc-audio');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<AudioViewer filePath="/vault/standup.m4a" mimeType="audio/mp4" />);

    await waitFor(() => {
      expect(readFileBytes).toHaveBeenCalledWith('/vault/standup.m4a');
      expect(audioElement(view.container).getAttribute('src')).toBe('blob:ipc-audio');
    });

    view.unmount();
    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:ipc-audio');
  });

  it('falls back to IPC readFileBytes when the asset protocol returns an error', async () => {
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:fallback-audio');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<AudioViewer filePath={SCOPED_AUDIO} />);
    const audio = audioElement(view.container);
    expect(audio.getAttribute('src')).toBe(`tauri://localhost${SCOPED_AUDIO}`);

    fireEvent(audio, new Event('error'));

    await waitFor(() => {
      expect(readFileBytes).toHaveBeenCalledWith(SCOPED_AUDIO);
      expect(audioElement(view.container).getAttribute('src')).toBe('blob:fallback-audio');
    });

    view.unmount();
    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:fallback-audio');
  });

  it('seeks to the cited moment once metadata loads', () => {
    const { container } = render(
      <AudioViewer filePath={SCOPED_AUDIO} seekToMs={760000} />
    );

    const audio = audioElement(container);
    fireEvent(audio, new Event('loadedmetadata'));

    expect(audio.currentTime).toBe(760);
  });

  it('seeks when a segment row is clicked', () => {
    const play = vi.spyOn(window.HTMLMediaElement.prototype, 'play');

    const { container } = render(
      <AudioViewer
        filePath={SCOPED_AUDIO}
        segments={[
          { startMs: 0, endMs: 45000, text: 'opening remarks' },
          { startMs: 45000, endMs: 90000, text: 'the numbers' },
          { startMs: 90000, endMs: 135000, text: 'next steps' },
        ]}
      />
    );

    const rows = screen.getAllByRole('button');
    expect(rows).toHaveLength(3);

    const third = rows[2];
    if (!third) throw new Error('third row missing');
    fireEvent.click(third);

    expect(audioElement(container).currentTime).toBe(90);
    expect(play).not.toHaveBeenCalled();

    play.mockRestore();
  });

  it('parses section start timestamps', () => {
    expect(parseSectionStartMs('12:40–13:25')).toBe(760000);
    expect(parseSectionStartMs('1:02:07–1:03:00')).toBe(3727000);
    expect(parseSectionStartMs(undefined)).toBeUndefined();
    expect(parseSectionStartMs('p. 12')).toBeUndefined();
  });

  it('maps chunk excerpts to segments', () => {
    const props = audioViewerPropsFromSource({
      section: '0:45–1:30',
      chunkExcerpts: [
        { chunkId: 'b', excerpt: 'later passage', section: '1:30–2:15' },
        { chunkId: 'a', excerpt: 'earlier passage', section: '0:45–1:30' },
      ],
    });

    expect(props.seekToMs).toBe(45000);
    expect(props.segments).toHaveLength(2);
    expect(props.segments?.[0]).toEqual({
      startMs: 45000,
      endMs: 90000,
      text: 'earlier passage',
      chunkId: 'a',
    });
    expect(props.segments?.[1]?.chunkId).toBe('b');
  });

  it('renders no list when there are no parseable segments', () => {
    render(<AudioViewer filePath={SCOPED_AUDIO} seekToMs={760000} />);

    expect(screen.queryAllByRole('button')).toHaveLength(0);
    expect(screen.getByText('Cited at 12:40')).toBeTruthy();
  });
});
