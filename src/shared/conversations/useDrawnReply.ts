import { useMemo } from 'react';

import type { ReplyPieceDto } from '@/lib/bindings';
import { drawReply, replyOf, type DrawnReply } from '@/utils/chat/replyPieces';

/**
 * How every surface that shows an assistant message draws it: from its pieces.
 * Memoized on `content`, `reply`, `enabled`, and `folder` so unchanged messages
 * skip normalization and reference scanning entirely.
 */
export function useDrawnReply(
  message: { content: string; reply?: readonly ReplyPieceDto[] | null },
  enabled = true,
  folder = false,
): DrawnReply | null {
  const { content, reply } = message;
  return useMemo(() => {
    if (!enabled) return null;
    if (!reply && !content) {
      return { markdown: '', readable: '', numbers: [], files: [] };
    }
    return drawReply(replyOf({ content, reply }), folder);
  }, [enabled, folder, content, reply]);
}
