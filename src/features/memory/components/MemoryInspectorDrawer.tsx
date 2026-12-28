import {
  ArrowUpRight,
  Check,
  CheckCircle2,
  Edit3,
  History,
  RotateCcw,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react';

import { Button } from '@/components/ui';
import { useHubMemoryAccessQuery } from '@/features/hub/api/queries';
import {
  useIsMemoryCommandRunning,
  useMemoryDetailQuery,
  useMemoryMutations,
} from '@/features/memory/api/queries';
import { useCoveringPanel } from '@/features/memory/hooks/useCoveringPanel';
import { MemoryStatusBadges } from '@/features/memory/shared/MemoryStatusBadges';
import {
  type MemoryTargets,
  NO_SCOPE,
  scopeFields,
  scopeValueOf,
} from '@/features/memory/shared/memoryTargets';
import { restoredUnusedNote } from '@/features/memory/shared/restoreNotice';
import type { MemoryCatalogItemDto, MemorySourceDto } from '@/lib/bindings';
import {
  formatBlockReason,
  formatClientAccess,
  formatMemoryKind,
  formatMemoryOrigin,
  formatRevisionStatus,
  formatShortDate,
  isMemoryReplaced,
  isPrivateScope,
} from '@/shared/memory/formatters';
import { SensitivityBadge } from '@/shared/memory/SensitivityBadge';
import { toast } from '@/stores/toastStore';

import { MemoryScopeSelect } from './MemoryScopeSelect';

interface MemoryInspectorDrawerProps {
  memoryId: string | null;
  targets: MemoryTargets;
  onClose: () => void;
  onEdit: (item: MemoryCatalogItemDto) => void;
  onOpenConversation: (conversationId: string) => void;
}

/** The screen the source chat is on, and what it is about there. */
function describeSource(source: MemorySourceDto): string {
  const folder = source.folderRoot ? `${source.folderName ?? ''} · ${source.folderRoot}` : null;
  if (source.reviewId) return folder ? `Review · ${folder}` : 'Review';
  if (folder) return `Explorer · ${folder}`;
  if (source.programId) return source.programTitle ? `Course · ${source.programTitle}` : 'Course';
  return 'Chat';
}

function describeReach(item: MemoryCatalogItemDto): string {
  switch (item.scope) {
    case 'folder':
      return `Can be used in chats about ${item.folderRoot ?? 'this folder'} and the folders inside it.`;
    case 'course':
      return 'Can be used in this course’s tutor chats.';
    case 'space':
      return 'Can be used in this space’s chats, but not in chats about a project or a course.';
    default:
      return 'Can be used in every chat.';
  }
}

/** What to call a scope the lists do not offer. */
function describeMissingScope(item: MemoryCatalogItemDto, loaded: boolean): string {
  switch (item.scope) {
    case 'space':
      return `Space: ${item.spaceName ?? 'Unknown'}${loaded ? ' (archived)' : ''}`;
    case 'folder':
      return `Project: ${item.folderName ?? 'Unknown'}`;
    case 'course':
      return `Course: ${item.programTitle ?? 'Unknown'}`;
    default:
      return 'Private (not used in any chat)';
  }
}

export function MemoryInspectorDrawer({
  memoryId,
  targets,
  onClose,
  onEdit,
  onOpenConversation,
}: MemoryInspectorDrawerProps) {
  const detailQuery = useMemoryDetailQuery(memoryId);
  const accessQuery = useHubMemoryAccessQuery(memoryId);
  const { applyCommand } = useMemoryMutations();
  const isBusy = useIsMemoryCommandRunning();
  const { panelRef, close } = useCoveringPanel(memoryId, onClose);

  if (!memoryId) return null;

  const item = detailQuery.data?.item;
  const source = detailQuery.data?.source ?? null;
  const revisions = detailQuery.data?.revisions ?? [];
  const isActive = item ? item.state === 'active' && !item.forgotten : false;

  const runAction = async (
    action: string,
    successText: string,
    scope = NO_SCOPE,
  ) => {
    if (!item) return;
    try {
      const { restoredUnused } = await applyCommand.mutateAsync({
        action,
        memoryId: item.id,
        text: null,
        ...scope,
        validFrom: null,
        validUntil: null,
      });
      if (restoredUnused) {
        toast.success(successText, { message: restoredUnusedNote(1) });
      } else {
        toast.success(successText);
      }
    } catch (error) {
      toast.error('Could not update memory', {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  return (
    <aside
      ref={panelRef}
      tabIndex={-1}
      aria-label="Memory details"
      // Beside the list there is no room for both below `lg`, so it covers it.
      className="flex w-[340px] shrink-0 flex-col border-l border-border-subtle bg-surface/60 focus:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring max-lg:absolute max-lg:inset-y-0 max-lg:right-0 max-lg:z-20 max-lg:max-w-full max-lg:bg-surface max-lg:shadow-lg"
    >
      <div className="flex items-center justify-between border-b border-border-subtle px-4 py-3">
        <span className="text-xs font-semibold uppercase tracking-wider text-text-tertiary">
          Memory details
        </span>
        <button
          type="button"
          onClick={close}
          aria-label="Close details"
          className="rounded-md p-1 text-text-muted hover:bg-[hsl(var(--text-primary)/0.06)] hover:text-text-primary"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-4 py-4">
        {detailQuery.isPending && (
          <p className="text-xs text-text-muted">Loading memory details…</p>
        )}

        {detailQuery.error && (
          <div role="alert" className="text-xs text-danger-fg">
            <p>{detailQuery.error.message}</p>
            <Button
              size="sm"
              variant="outline"
              className="mt-2"
              disabled={detailQuery.isFetching}
              onClick={() => void detailQuery.refetch()}
            >
              Retry
            </Button>
          </div>
        )}

        {item && (
          <>
            {/* Statement & badges */}
            <div>
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="rounded bg-[hsl(var(--text-primary)/0.06)] px-1.5 py-0.5 text-xxs font-medium text-text-secondary">
                  {formatMemoryKind(item.kind)}
                </span>
                <span className="rounded bg-[hsl(var(--text-primary)/0.05)] px-1.5 py-0.5 text-xxs text-text-tertiary">
                  {formatMemoryOrigin(item.origin)}
                </span>
                {!isPrivateScope(item.scope) && (
                  <SensitivityBadge sensitivity={item.spaceSensitivity} />
                )}
                <MemoryStatusBadges item={item} />
              </div>

              <p className="mt-2.5 text-sm font-medium leading-relaxed text-text-primary">
                {item.label}
              </p>

              <p className="mt-2 text-xs text-text-muted tabular-nums">
                Saved {formatShortDate(item.learnedAt)}
                {item.verifiedAt
                  ? ` · Checked ${formatShortDate(item.verifiedAt)}`
                  : ' · Unchecked'}
                {item.validFrom ? ` · From ${formatShortDate(item.validFrom)}` : ''}
                {item.validUntil ? ` · Until ${formatShortDate(item.validUntil)}` : ''}
              </p>
            </div>

            {/* Actions */}
            <div className="flex flex-wrap gap-2 border-y border-border-subtle py-3">
              {isActive && (
                <>
                  {!item.verifiedAt && (
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={isBusy}
                      onClick={() => void runAction('verify', 'Marked as checked')}
                    >
                      <CheckCircle2 className="mr-1.5 h-3.5 w-3.5" />
                      Verify
                    </Button>
                  )}
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={isBusy}
                    onClick={() => onEdit(item)}
                  >
                    <Edit3 className="mr-1.5 h-3.5 w-3.5" />
                    Correct
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    className="text-text-tertiary hover:text-danger-fg"
                    disabled={isBusy}
                    onClick={() => void runAction('forget', 'Memory forgotten')}
                  >
                    <Trash2 className="mr-1.5 h-3.5 w-3.5" />
                    Forget
                  </Button>
                </>
              )}

              {item.forgotten && !isMemoryReplaced(item) && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={isBusy}
                  onClick={() => void runAction('restore', 'Memory restored')}
                >
                  <RotateCcw className="mr-1.5 h-3.5 w-3.5" />
                  Restore memory
                </Button>
              )}

              {source && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => onOpenConversation(source.conversationId)}
                >
                  Open chat
                  <ArrowUpRight className="ml-1 h-3.5 w-3.5" />
                </Button>
              )}
            </div>

            {source && (
              <div>
                <h4 className="text-xxs font-medium uppercase tracking-wider text-text-tertiary">
                  Learned in
                </h4>
                <p className="mt-1.5 text-xs text-text-secondary">{source.title}</p>
                <p className="mt-0.5 text-xxs break-all text-text-muted">{describeSource(source)}</p>
              </div>
            )}

            {/* Scope changer */}
            {isActive && (
              <div>
                <span className="mb-1.5 block text-xxs font-medium uppercase tracking-wider text-text-tertiary">
                  Sharing scope
                </span>
                <MemoryScopeSelect
                  // Another memory starts with a closed picker and an empty search.
                  key={item.id}
                  value={scopeValueOf(item)}
                  onChange={(value) =>
                    void runAction('scope', 'Sharing scope changed', scopeFields(value))
                  }
                  targets={targets}
                  label="Change memory scope"
                  disabled={isBusy}
                  conversationLabel={item.isSystemLedger ? undefined : 'Source conversation only'}
                  missingLabel={describeMissingScope(item, targets.loaded)}
                  source={source}
                />
                {item.scope !== 'conversation' && (
                  <p className="mt-1.5 text-xxs break-words text-text-muted">
                    {describeReach(item)}
                    {!item.isSystemLedger && ' The chat it was learned in can always use it.'}
                  </p>
                )}
              </div>
            )}

            {/* Evidence */}
            <div>
              <h4 className="text-xxs font-medium uppercase tracking-wider text-text-tertiary">
                Quoted evidence
              </h4>
              {item.evidence.length === 0 ? (
                <p className="mt-1.5 text-xs italic text-text-muted">No quotation recorded.</p>
              ) : (
                <ul className="mt-2 space-y-2">
                  {item.evidence.map((ev, idx) => (
                    <li
                      key={`${ev.messageId}-${ev.startByte}-${idx}`}
                      className="rounded-lg border border-border-subtle bg-surface-sunken/50 p-2.5"
                    >
                      {ev.text ? (
                        <blockquote className="border-l-2 border-accent/50 pl-2.5 font-serif text-sm italic leading-relaxed text-text-secondary">
                          “{ev.text}”
                        </blockquote>
                      ) : (
                        <p className="text-xs italic text-text-muted">
                          Source message was edited or removed.
                        </p>
                      )}
                      <p className="mt-1 text-xxs text-text-tertiary">
                        {ev.role} · message {ev.sequence}
                      </p>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            {/* External Access (computed by pure Rust Policy) */}
            <div>
              <div className="flex items-center gap-1.5">
                <ShieldCheck className="h-3.5 w-3.5 text-text-muted" />
                <h4 className="text-xxs font-medium uppercase tracking-wider text-text-tertiary">
                  Connected apps
                </h4>
              </div>
              {accessQuery.isPending ? (
                <p className="mt-1.5 text-xs text-text-muted">Checking access…</p>
              ) : accessQuery.error ? (
                <div role="alert" className="mt-1.5 text-xs text-danger-fg">
                  <p>Could not check who can read this: {accessQuery.error.message}</p>
                  <Button
                    size="sm"
                    variant="outline"
                    className="mt-2"
                    disabled={accessQuery.isFetching}
                    onClick={() => void accessQuery.refetch()}
                  >
                    Retry
                  </Button>
                </div>
              ) : (accessQuery.data?.length ?? 0) === 0 ? (
                <p className="mt-1.5 text-xs text-text-muted">
                  No active external clients registered.
                </p>
              ) : (
                <ul className="mt-2 space-y-1.5">
                  {accessQuery.data?.map((client) => {
                    const access = formatClientAccess(client);
                    return (
                      <li
                        key={client.clientId}
                        className="flex items-center justify-between gap-2 rounded-lg border border-border-subtle bg-surface px-2.5 py-1.5 text-xs"
                      >
                        <span className="min-w-0 truncate font-medium text-text-primary">
                          {client.clientName}
                        </span>
                        {access ? (
                          <span className="inline-flex shrink-0 items-center gap-1 text-xxs font-medium text-[hsl(var(--success-fg))]">
                            <Check className="h-3 w-3" />
                            {access}
                          </span>
                        ) : (
                          <span className="shrink-0 text-xxs text-text-muted">
                            {formatBlockReason(client.blockReason)}
                          </span>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>

            {/* Revision Lineage */}
            {revisions.length > 1 && (
              <div>
                <div className="flex items-center gap-1.5">
                  <History className="h-3.5 w-3.5 text-text-muted" />
                  <h4 className="text-xxs font-medium uppercase tracking-wider text-text-tertiary">
                    Revision history ({revisions.length})
                  </h4>
                </div>
                <ol className="mt-2 space-y-2 border-l border-border-subtle pl-3">
                  {revisions.map((rev) => (
                    <li key={rev.id} className="text-xs">
                      <p className="text-xxs text-text-muted tabular-nums">
                        {formatShortDate(rev.learnedAt)} · {formatRevisionStatus(rev, item)}
                      </p>
                      <p className="mt-0.5 text-text-secondary">{rev.label}</p>
                    </li>
                  ))}
                </ol>
              </div>
            )}
          </>
        )}
      </div>
    </aside>
  );
}
