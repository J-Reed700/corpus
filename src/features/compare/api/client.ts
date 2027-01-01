import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';
import type {
  CompareDocumentsRequest,
  CompareTableDto,
} from '@/types/api/compare';

export const compareApi = {
  compareDocuments: async (
    request: CompareDocumentsRequest,
    runId: string,
  ): Promise<ApiResult<CompareTableDto>> =>
    apiCall('compare_documents', { request, runId }),
  /** Stops the run `compareDocuments` was given this id for, and no other. */
  cancelCompareDocuments: async (runId: string): Promise<ApiResult<boolean>> =>
    apiCall('cancel_compare_documents', { runId }),
};
