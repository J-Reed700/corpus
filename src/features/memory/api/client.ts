import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type { ApiResult } from '@/types';

/**
 * Thin IPC wrappers for the global Memory Workspace (`memory` plugin).
 *
 * Uses `apiCall` and type-only `@/lib/bindings` imports so the initial
 * entry bundle carries zero runtime overhead.
 */
export const memoryApi = {
  listCatalog: (
    request?: Wire.MemoryCatalogRequestDto | null,
  ): Promise<ApiResult<Wire.MemoryCatalogPageDto>> =>
    apiCall('memory_list_catalog', { request: request ?? null }),

  getSummaryCounts: (): Promise<ApiResult<Wire.MemorySummaryCountsDto>> =>
    apiCall('memory_get_summary_counts'),

  listTargets: (): Promise<ApiResult<Wire.MemoryTargetsDto>> => apiCall('memory_list_targets'),

  getDetail: (memoryId: string): Promise<ApiResult<Wire.MemoryDetailDto>> =>
    apiCall('memory_get_detail', { memoryId }),

  create: (
    request: Wire.MemoryCreateRequestDto,
  ): Promise<ApiResult<Wire.MemoryMutationResultDto>> =>
    apiCall('memory_create', { request }),

  applyCommand: (
    request: Wire.MemoryCommandRequestDto,
  ): Promise<ApiResult<Wire.MemoryMutationResultDto>> =>
    apiCall('memory_apply_command', { request }),

  bulkCommand: (
    request: Wire.MemoryBulkCommandRequestDto,
  ): Promise<ApiResult<Wire.MemoryBulkCommandResultDto>> =>
    apiCall('memory_bulk_command', { request }),
};

/**
 * Prefixed client facade registered into `vaultClients` (`src/lib/api/apiClients.ts`).
 */
export const memoryVaultClient = {
  memoryListCatalog: memoryApi.listCatalog,
  memoryGetSummaryCounts: memoryApi.getSummaryCounts,
  memoryListTargets: memoryApi.listTargets,
  memoryGetDetail: memoryApi.getDetail,
  memoryCreate: memoryApi.create,
  memoryApplyCommand: memoryApi.applyCommand,
  memoryBulkCommand: memoryApi.bulkCommand,
};
