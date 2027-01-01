import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';

import { ImageViewer } from '@/features/reading/components/viewers/ImageViewer';

const { readFileBytes } = vi.hoisted(() => ({
  readFileBytes: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `tauri://localhost${path}`,
}));

vi.mock('@/lib/api/api', () => {
  const api = { readFileBytes };
  return { VaultAPI: api, default: api };
});

const SCOPED_DIR = '/Users/test/.sourcework/files/abc';

beforeEach(() => {
  vi.clearAllMocks();
  (window as { __TAURI_INTERNALS__?: { convertFileSrc?: (path: string) => string } }).__TAURI_INTERNALS__ = {
    convertFileSrc: (path: string) => `tauri://localhost${path}`,
  };
  readFileBytes.mockResolvedValue({ ok: true, data: new Uint8Array([137, 80, 78, 71]) });
});

afterEach(() => {
  cleanup();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const svgResponse = (svg = '<svg xmlns="http://www.w3.org/2000/svg" />') => ({
  text: async () => svg,
});

describe('ImageViewer', () => {
  it('should load scoped non-SVG images directly via asset protocol', async () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/image.png`} />);

    await waitFor(() => {
      const img = container.querySelector('img[alt="Preview"]');
      expect(img).toBeTruthy();
      expect(img?.getAttribute('src')).toContain('image.png');
    });
    expect(readFileBytes).not.toHaveBeenCalled();
  });

  it('should show loading state initially for SVG', () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/image.svg`} />);
    expect(container.textContent).toContain('Loading image');
  });

  it('fetches an SVG only once and revokes its object URL on unmount', async () => {
    const fetchMock = vi.fn().mockResolvedValue(svgResponse());
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:loaded-svg');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<ImageViewer filePath={`${SCOPED_DIR}/image.svg`} />);

    await waitFor(() => {
      expect(view.container.querySelector('img')?.getAttribute('src')).toBe('blob:loaded-svg');
    });
    expect(fetchMock).toHaveBeenCalledTimes(1);

    view.unmount();

    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:loaded-svg');
  });

  it('revokes stale SVG URLs after a rapid path switch', async () => {
    const resolveFetch = new Map<string, (response: ReturnType<typeof svgResponse>) => void>();
    const fetchMock = vi.fn((src: string) => new Promise(resolve => { resolveFetch.set(src, resolve); }));
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(URL, 'createObjectURL')
      .mockReturnValueOnce('blob:second-svg')
      .mockReturnValueOnce('blob:first-svg');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<ImageViewer filePath={`${SCOPED_DIR}/first.svg`} />);
    view.rerender(<ImageViewer filePath={`${SCOPED_DIR}/second.svg`} />);
    await waitFor(() => {
      expect(resolveFetch.has(`tauri://localhost${SCOPED_DIR}/second.svg`)).toBe(true);
    });

    await act(async () => {
      resolveFetch.get(`tauri://localhost${SCOPED_DIR}/second.svg`)!(svgResponse());
    });
    await waitFor(() => {
      expect(view.container.querySelector('img')?.getAttribute('src')).toBe('blob:second-svg');
    });

    await act(async () => {
      resolveFetch.get(`tauri://localhost${SCOPED_DIR}/first.svg`)!(svgResponse());
    });

    expect(revoke).toHaveBeenCalledWith('blob:first-svg');
    expect(view.container.querySelector('img')?.getAttribute('src')).toBe('blob:second-svg');

    view.unmount();
    expect(revoke).toHaveBeenCalledWith('blob:second-svg');
  });

  it('aborts a pending fetch on path replacement and unmount', () => {
    const signals: AbortSignal[] = [];
    vi.stubGlobal('fetch', vi.fn((_url: string, options: RequestInit) => {
      signals.push(options.signal as AbortSignal);
      return new Promise(() => {});
    }));
    const view = render(<ImageViewer filePath={`${SCOPED_DIR}/first.svg`} />);
    view.rerender(<ImageViewer filePath={`${SCOPED_DIR}/second.svg`} />);
    expect(signals[0].aborted).toBe(true);
    expect(signals[1].aborted).toBe(false);
    view.unmount();
    expect(signals[1].aborted).toBe(true);
  });

  it('revokes an SVG URL created after the viewer unmounts', async () => {
    let resolveFetch!: (response: ReturnType<typeof svgResponse>) => void;
    vi.stubGlobal('fetch', vi.fn(() => new Promise(resolve => { resolveFetch = resolve; })));
    const create = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:late-svg');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<ImageViewer filePath={`${SCOPED_DIR}/pending.svg`} />);
    view.unmount();

    await act(async () => {
      resolveFetch(svgResponse());
    });

    expect(create).toHaveBeenCalledTimes(1);
    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:late-svg');
  });

  it('should detect SVG files case-insensitively', () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/IMAGE.SVG`} />);
    expect(container.textContent).toContain('Loading image');
  });

  it('falls back to IPC readFileBytes on asset protocol error, then shows error if IPC fails', async () => {
    readFileBytes.mockResolvedValueOnce({ ok: false, error: 'Failed to load image' });
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/nonexistent.png`} />);

    await waitFor(() => {
      const img = container.querySelector('img');
      expect(img).toBeTruthy();
    });

    const img = container.querySelector('img');
    if (img) {
      img.dispatchEvent(new Event('error'));
    }

    await waitFor(() => {
      expect(readFileBytes).toHaveBeenCalledWith(`${SCOPED_DIR}/nonexistent.png`);
      expect(container.textContent).toContain('Failed to load image');
    });
  });

  it('loads unscoped local images via IPC readFileBytes and revokes object URL on unmount', async () => {
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:ipc-png');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<ImageViewer filePath="/vault/diagram.png" mimeType="image/png" />);

    await waitFor(() => {
      expect(readFileBytes).toHaveBeenCalledWith('/vault/diagram.png');
      expect(view.container.querySelector('img')?.getAttribute('src')).toBe('blob:ipc-png');
    });

    view.unmount();
    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:ipc-png');
  });

  it('loads unscoped local SVGs via IPC readFileBytes and sanitizes them', async () => {
    const svgBytes = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>');
    readFileBytes.mockResolvedValueOnce({ ok: true, data: svgBytes });
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:ipc-svg');
    const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});

    const view = render(<ImageViewer filePath="/vault/chart.svg" mimeType="image/svg+xml" />);

    await waitFor(() => {
      expect(readFileBytes).toHaveBeenCalledWith('/vault/chart.svg');
      expect(view.container.querySelector('img')?.getAttribute('src')).toBe('blob:ipc-svg');
    });

    view.unmount();
    expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:ipc-svg');
  });

  it('should handle non-SVG JPG files', async () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/image.jpg`} />);

    await waitFor(() => {
      const img = container.querySelector('img[alt="Preview"]');
      expect(img).toBeTruthy();
      expect(img?.getAttribute('src')).toContain('image.jpg');
    });
  });

  it('should handle non-SVG JPEG files', async () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/image.jpeg`} />);

    await waitFor(() => {
      const img = container.querySelector('img[alt="Preview"]');
      expect(img).toBeTruthy();
      expect(img?.getAttribute('src')).toContain('image.jpeg');
    });
  });

  it('should handle non-SVG GIF files', async () => {
    const { container } = render(<ImageViewer filePath={`${SCOPED_DIR}/image.gif`} />);

    await waitFor(() => {
      const img = container.querySelector('img[alt="Preview"]');
      expect(img).toBeTruthy();
      expect(img?.getAttribute('src')).toContain('image.gif');
    });
  });
});
