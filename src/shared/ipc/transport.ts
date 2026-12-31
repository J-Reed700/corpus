import { invoke, type InvokeArgs } from '@tauri-apps/api/core';

import type { CommandArgs, CommandResults } from '@/lib/bindings';
import { parseApiError } from '@/lib/errors/errorHandling';
import type { ApiResult } from '@/types';
import { diagnostics } from '@/utils/diagnostics/diagnostics';

import { COMMAND_PLUGINS, type CommandName } from './routes.generated';

export type { CommandName } from './routes.generated';

/** A command's argument list: optional when every argument may be left out. */
export type CommandArgList<C extends CommandName> = undefined extends CommandArgs[C]
  ? [args?: CommandArgs[C]]
  : [args: CommandArgs[C]];

/**
 * Invoke a command through the plugin that registers it and wrap the outcome
 * in an ApiResult. Failures are recorded in diagnostics, never thrown.
 */
export async function apiCall<C extends CommandName>(
  command: C,
  ...[args]: CommandArgList<C>
): Promise<ApiResult<CommandResults[C]>> {
  try {
    const data = await invoke<CommandResults[C]>(
      `plugin:${COMMAND_PLUGINS[command]}|${command}`,
      (args ?? {}) as InvokeArgs,
    );
    return { ok: true, data };
  } catch (error) {
    const apiError = parseApiError(error);
    diagnostics.capture(
      apiError,
      `API · ${command}`,
      error instanceof Error ? { stack: error.stack } : undefined,
    );
    return {
      ok: false,
      error: apiError.message,
      details: apiError,
    };
  }
}
