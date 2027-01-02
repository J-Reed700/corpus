import type { ReactNode } from 'react';

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { MotionConfig } from 'framer-motion';

import { ApiProvider, type ApiClient } from '@/contexts/ApiContext';
import { ConversationsProvider } from '@/features/chat/shell';
import VaultAPI from '@/lib/api/api';
import { queryClient as defaultQueryClient } from '@/lib/query/queryClient';

interface AppProvidersProps {
  children: ReactNode;
  api?: ApiClient;
  queryClient?: QueryClient;
}

/** Keep service and cache dependencies together for the lifetime of a tree. */
export function AppProviders({ children, api = VaultAPI, queryClient = defaultQueryClient }: AppProvidersProps) {
  return (
    <MotionConfig reducedMotion="user">
      <ApiProvider client={api}>
        <QueryClientProvider client={queryClient}>
          <ConversationsProvider>{children}</ConversationsProvider>
        </QueryClientProvider>
      </ApiProvider>
    </MotionConfig>
  );
}
