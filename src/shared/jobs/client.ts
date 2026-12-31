import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';

export const jobsApi = {
  listJobs: (kinds: readonly string[]): Promise<ApiResult<Wire.JobDto[]>> =>
    apiCall('list_jobs', { kinds: [...kinds] }),
};
