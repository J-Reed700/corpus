import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';

export const activityApi = {
  getActivitySnapshot: (): Promise<ApiResult<Wire.ActivitySnapshotDto>> =>
    apiCall('activity_snapshot'),
};
