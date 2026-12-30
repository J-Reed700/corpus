import { beforeEach, describe, expect, it } from 'vitest';

import {
  ARTIFACT_DEFAULT_WIDTH,
  ARTIFACT_MAX_WIDTH,
  ARTIFACT_MIN_WIDTH,
  defaultArtifactTitle,
  inferArtifactKind,
  useArtifactStore,
} from '../artifactStore';

describe('artifactStore', () => {
  beforeEach(() => {
    localStorage.clear();
    useArtifactStore.setState({ artifact: null, width: ARTIFACT_DEFAULT_WIDTH, paneCount: 0 });
  });

  it('infers artifact kind and readable default titles', () => {
    expect(inferArtifactKind('svg', '<svg></svg>')).toBe('svg');
    expect(inferArtifactKind('xml', '<svg viewBox="0 0 10 10"></svg>')).toBe('svg');
    expect(inferArtifactKind('markdown', '# Hello')).toBe('markdown');
    expect(inferArtifactKind('rust', 'fn main() {}')).toBe('code');
    expect(defaultArtifactTitle('rust')).toBe('Rust snippet');
    expect(defaultArtifactTitle('sql')).toBe('SQL query');
    expect(defaultArtifactTitle('')).toBe('Code snippet');
  });

  it('opens, closes, clamps width, and tracks mounted panes', () => {
    const unregister = useArtifactStore.getState().registerPane();
    expect(useArtifactStore.getState().paneCount).toBe(1);

    useArtifactStore.getState().open({ code: 'fn main() {}', language: 'rust' });
    expect(useArtifactStore.getState().artifact).toMatchObject({
      title: 'Rust snippet',
      language: 'rust',
      code: 'fn main() {}',
      kind: 'code',
    });

    useArtifactStore.getState().setWidth(9999);
    expect(useArtifactStore.getState().width).toBe(ARTIFACT_MAX_WIDTH);
    useArtifactStore.getState().setWidth(10);
    expect(useArtifactStore.getState().width).toBe(ARTIFACT_MIN_WIDTH);

    useArtifactStore.getState().close();
    expect(useArtifactStore.getState().artifact).toBeNull();

    unregister();
    expect(useArtifactStore.getState().paneCount).toBe(0);
  });
});
