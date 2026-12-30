import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/primitives/tooltip';

import { RailEnginePill } from './RailEnginePill';
import { useModelWarmupStore } from '../stores/modelWarmupStore';

const h = vi.hoisted(() => ({
  loaded: [] as Array<{ model: { kind: 'local'; model_id: string } | { kind: 'llama_cpp'; model: string }; degraded?: string | null }>,
}));

vi.mock('../hooks/useLoadedModels', () => ({
  useLoadedModels: () => h.loaded,
}));

function Location() {
  const location = useLocation();
  return <output aria-label="loc">{location.pathname + location.search}</output>;
}

function renderPill(compact = false) {
  return render(
    <TooltipProvider>
      <MemoryRouter initialEntries={['/home']}>
        <RailEnginePill compact={compact} />
        <Location />
      </MemoryRouter>
    </TooltipProvider>,
  );
}

describe('RailEnginePill', () => {
  beforeEach(() => {
    h.loaded = [];
    useModelWarmupStore.getState().reset();
  });

  it('renders nothing when no model is loaded or warming up', () => {
    renderPill();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('shows the active local model and jumps to Models & Roles on click', () => {
    h.loaded = [{ model: { kind: 'local', model_id: 'org/Qwen3-32B-Q4_K_M.gguf' }, degraded: null }];
    renderPill();
    const btn = screen.getByRole('button', { name: 'Model engine: Qwen3-32B-Q4_K_M (Ready)' });
    expect(btn).toBeInTheDocument();
    fireEvent.click(btn);
    expect(screen.getByRole('status', { name: 'loc' })).toHaveTextContent('/settings?tab=downloaded-models');
  });

  it('surfaces degraded CPU fallback clearly', () => {
    h.loaded = [{ model: { kind: 'local', model_id: 'llama-3.gguf' }, degraded: 'Metal VRAM full' }];
    renderPill();
    expect(screen.getByRole('button', { name: 'Model engine: llama-3 (On CPU)' })).toBeInTheDocument();
  });
});
