import { useMemo } from 'react';

import { parseImages } from '@/features/chat/controller/messageMetadata';
import type { ChatImage, DisplayMessage } from '@/types/domain/conversation';

const EMPTY_ATTACHMENTS: string[] = [];
const EMPTY_PICTURES: ChatImage[] = [];

interface ParsedMessageMetadata {
  attachments?: unknown;
  continuedFrom?: { conversationId?: unknown; title?: unknown };
  images?: unknown;
  picturesSeen?: unknown;
  error?: unknown;
  cancelled?: unknown;
}

/**
 * Parses `message.metadata` once per message and extracts attachments,
 * pictures, continuation lineage, and failure/cancellation flags.
 */
export function useMessageMetadata(
  message: DisplayMessage,
  isUser: boolean,
  isFailed = false,
) {
  const rawMetadata = 'metadata' in message ? message.metadata : undefined;
  const directImages = 'images' in message ? message.images : undefined;
  const directError = 'error' in message ? message.error : undefined;

  return useMemo(() => {
    let parsed: ParsedMessageMetadata | null = null;
    if (rawMetadata) {
      try {
        const value: unknown = JSON.parse(rawMetadata);
        if (value && typeof value === 'object') {
          parsed = value as ParsedMessageMetadata;
        }
      } catch {
        // Malformed historical metadata is ignored gracefully.
      }
    }

    const attachmentNames =
      isUser && Array.isArray(parsed?.attachments)
        ? parsed.attachments.filter((name): name is string => typeof name === 'string')
        : EMPTY_ATTACHMENTS;

    const continuedFrom =
      !isUser && typeof parsed?.continuedFrom?.conversationId === 'string'
        ? {
            conversationId: parsed.continuedFrom.conversationId,
            title:
              typeof parsed.continuedFrom.title === 'string'
                ? parsed.continuedFrom.title
                : 'the earlier chat',
          }
        : null;

    const pictures = isUser
      ? (directImages ?? (parsed?.images ? parseImages(parsed.images) : EMPTY_PICTURES))
      : EMPTY_PICTURES;

    const picturesSeen =
      isUser && typeof parsed?.picturesSeen === 'boolean'
        ? parsed.picturesSeen
        : null;

    const trimmedDirectError =
      typeof directError === 'string' && directError.trim() ? directError.trim() : undefined;
    const trimmedMetaError =
      typeof parsed?.error === 'string' && parsed.error.trim() ? parsed.error.trim() : undefined;
    const errorMessage = trimmedDirectError ?? (isFailed ? trimmedMetaError : undefined);
    const isCancelled = parsed?.cancelled === true;

    return {
      attachmentNames,
      pictures,
      picturesSeen,
      continuedFrom,
      errorMessage,
      isCancelled,
    };
  }, [rawMetadata, directImages, directError, isUser, isFailed]);
}
