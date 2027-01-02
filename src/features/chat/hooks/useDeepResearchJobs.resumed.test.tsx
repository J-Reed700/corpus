import type { ReactNode } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';

import { conversationUiStore, isResumedTurn } from '@/features/chat/stores/conversationUiStore';
import type { JobDto } from '@/shared/jobs/jobs';
import { jobFixture } from '@/tests/fixtures/jobs';

import { DEEP_RESEARCH_JOB, useDeepResearchJobs } from './useDeepResearchJobs';

const h = vi.hoisted(() => ({
  listJobs: vi.fn(),
  publish: null as null | ((event: { payload: unknown }) => void),
}));
vi.mock('@/contexts/ApiContext', () => {
  const api = { listJobs: h.listJobs };
  return { useApi: () => api };
});
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, handler: (event: { payload: unknown }) => void) => {
    h.publish = handler;
    return () => undefined;
  }),
}));

const job = (overrides: Partial<JobDto> = {}) =>
  jobFixture({ id: 'job-1', kind: DEEP_RESEARCH_JOB, subjectId: 'chat-1', status: 'running', ...overrides });
const turnOf = (id: string) => conversationUiStore.getState().inFlightGenerations.get(id);

function mount() {
  const client = new QueryClient();
  const invalidate = vi.spyOn(client, 'invalidateQueries');
  renderHook(() => useDeepResearchJobs(), {
    wrapper: ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  });
  return invalidate;
}

beforeEach(() => {
  conversationUiStore.setState({ inFlightGenerations: new Map() });
});

it('shows a resumed turn as answering until it ends, then rereads its conversation', async () => {
  h.listJobs.mockResolvedValue({ ok: true, data: [job()] });
  const invalidate = mount();
  await waitFor(() => expect(turnOf('chat-1')).toBeDefined());
  expect(isResumedTurn(turnOf('chat-1')!)).toBe(true);

  act(() => h.publish!({ payload: job({ status: 'completed', finishedAt: 2 }) }));
  expect(turnOf('chat-1')).toBeUndefined();
  expect(invalidate).toHaveBeenCalled();
});

it('leaves a turn this window asked for alone', async () => {
  conversationUiStore.setState({ inFlightGenerations: new Map([['chat-1', 'request-1']]) });
  h.listJobs.mockResolvedValue({ ok: true, data: [job(), job({ id: 'job-2', subjectId: 'chat-2' })] });
  const invalidate = mount();
  await waitFor(() => expect(turnOf('chat-2')).toBeDefined());
  expect(turnOf('chat-1')).toBe('request-1');
  act(() => h.publish!({ payload: job({ status: 'completed', finishedAt: 2 }) }));
  expect(turnOf('chat-1')).toBe('request-1');
  expect(invalidate).not.toHaveBeenCalled();
});

it('does not show a turn that ended while the list was being read', async () => {
  let answer!: (value: unknown) => void;
  h.listJobs.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
  mount();
  await waitFor(() => expect(h.publish).not.toBeNull());
  act(() => h.publish!({ payload: job({ status: 'failed', finishedAt: 2 }) }));
  await act(async () => { answer({ ok: true, data: [job()] }); });
  expect(turnOf('chat-1')).toBeUndefined();
});
