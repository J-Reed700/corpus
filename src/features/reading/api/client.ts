import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';

export const readingApi = {
  getWebPageSnapshot: (
    conversationId: string,
    url: string,
  ): Promise<ApiResult<Wire.WebPageSnapshotDto | null>> =>
    apiCall('get_web_page_snapshot', { conversationId, url }),

  captureWebPageSnapshot: (
    conversationId: string,
    url: string,
  ): Promise<ApiResult<Wire.WebPageSnapshotDto>> =>
    apiCall('capture_web_page_snapshot', { conversationId, url }),

  listWebPageSnapshots: (
    conversationId: string,
  ): Promise<ApiResult<Wire.WebPageSnapshotDto[]>> =>
    apiCall('list_web_page_snapshots', { conversationId }),
};
