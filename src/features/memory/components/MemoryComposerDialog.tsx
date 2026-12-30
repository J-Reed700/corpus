import { useEffect, useRef, useState } from 'react';

import { useDiscardGuard } from '@/components/ConfirmDialog';
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Textarea,
} from '@/components/ui';
import { DatePicker } from '@/components/ui/DatePicker';
import { useMemoryMutations } from '@/features/memory/api/queries';
import {
  type MemoryTargets,
  NO_SCOPE,
  scopeFields,
  type ScopeValue,
} from '@/features/memory/shared/memoryTargets';
import type { MemoryCatalogItemDto } from '@/lib/bindings';
import {
  normalizeSensitivity,
  SENSITIVITY_META,
  WRITABLE_MEMORY_KINDS,
} from '@/shared/memory/formatters';
import { SensitivityBadge } from '@/shared/memory/SensitivityBadge';
import { toast } from '@/stores/toastStore';
import {
  dateToDay,
  dayToDate,
  localDayOf,
  validityRangeInstants,
} from '@/utils/formatting/validityDates';

import { MemoryScopeSelect } from './MemoryScopeSelect';

interface MemoryComposerFormProps {
  onClose: () => void;
  onSaved?: (itemId: string) => void;
  targets: MemoryTargets;
  /** Who a new memory is shared with unless told otherwise; Personal without one. */
  defaultScope?: ScopeValue | null;
  editingItem?: MemoryCatalogItemDto | null;
}

interface MemoryComposerDialogProps extends MemoryComposerFormProps {
  isOpen: boolean;
}

export function MemoryComposerDialog({ isOpen, ...form }: MemoryComposerDialogProps) {
  const [dirty, setDirty] = useState(false);
  const discard = useDiscardGuard({ open: isOpen, dirty, onClose: form.onClose });
  return (
    <>
      <Dialog open={isOpen} onOpenChange={discard.onOpenChange}>
        <DialogContent className="max-w-lg" onInteractOutside={discard.onInteractOutside}>
          <DialogTitle>{form.editingItem ? 'Correct memory' : 'Remember something new'}</DialogTitle>
          <DialogDescription>
            {form.editingItem
              ? 'Replaces this memory. The earlier wording stays in its history.'
              : 'Sourcework uses this in the chats you share it with.'}
          </DialogDescription>
          <MemoryComposerForm
            key={form.editingItem?.id ?? 'new'}
            {...form}
            onDirtyChange={setDirty}
          />
        </DialogContent>
      </Dialog>
      {discard.confirmDialog}
    </>
  );
}

/** Mounted once per opening, so a background refresh never resets what is typed. */
function MemoryComposerForm({
  onClose,
  onSaved,
  targets,
  defaultScope = null,
  editingItem = null,
  onDirtyChange,
}: MemoryComposerFormProps & { onDirtyChange: (dirty: boolean) => void }) {
  const { create, applyCommand } = useMemoryMutations();
  // What the form opened with, which a background refresh does not move.
  const [initial] = useState(() => ({
    text: editingItem?.label ?? '',
    kind: 'user_fact',
    scope: defaultScope ?? 'personal',
    validFrom: localDayOf(editingItem?.validFrom),
    validUntil: localDayOf(editingItem?.validUntil),
  }));
  const [text, setText] = useState(initial.text);
  const [kind, setKind] = useState(initial.kind);
  const [scope, setScope] = useState<ScopeValue>(initial.scope);
  const [validFrom, setValidFrom] = useState(initial.validFrom);
  const [validUntil, setValidUntil] = useState(initial.validUntil);
  const dirty =
    text !== initial.text ||
    kind !== initial.kind ||
    scope !== initial.scope ||
    validFrom !== initial.validFrom ||
    validUntil !== initial.validUntil;
  useEffect(() => {
    onDirtyChange(dirty);
    return () => onDirtyChange(false);
  }, [dirty, onDirtyChange]);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const chosen = scopeFields(scope);
  const selectedSpace = targets.all.find((target) => target.kind === 'space' && target.value === scope);
  const isPending = create.isPending || applyCommand.isPending;
  const isDateOnlyEdit = text.trim() === editingItem?.label.trim();
  // `yyyy-MM-dd` days sort as text. The calendar stops this being picked for the
  // end date, but the start date can still be moved past it.
  const endsBeforeStart = validFrom !== '' && validUntil !== '' && validUntil < validFrom;

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    const trimmed = text.trim();
    if (!trimmed || isPending || endsBeforeStart) return;
    const dates = validityRangeInstants(
      validFrom,
      validUntil,
      editingItem?.validFrom,
      editingItem?.validUntil,
    );

    try {
      const saved = editingItem
        ? isDateOnlyEdit
          ? await applyCommand.mutateAsync({
              action: 'dates',
              memoryId: editingItem.id,
              text: null,
              ...NO_SCOPE,
              ...dates,
            })
          : await applyCommand.mutateAsync({
              action: 'correct',
              memoryId: editingItem.id,
              text: trimmed,
              ...NO_SCOPE,
              ...dates,
            })
        : await create.mutateAsync({
            text: trimmed,
            kind,
            ...chosen,
            ...dates,
          });
      toast.success(
        editingItem
          ? isDateOnlyEdit
            ? 'Memory dates updated'
            : 'Memory corrected'
          : 'Memory saved',
      );
      // Closed while saving: whatever is open now is not this form's to close.
      if (!mounted.current) return;
      onSaved?.(saved.itemId);
      onClose();
    } catch (error) {
      toast.error(
        editingItem
          ? isDateOnlyEdit
            ? 'Could not update memory dates'
            : 'Could not correct memory'
          : 'Could not save memory',
        {
          message: error instanceof Error ? error.message : String(error),
        },
      );
    }
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)} className="mt-3 space-y-4">
      <div>
        <label htmlFor="memory-composer-text" className="mb-1.5 block text-xs font-medium text-text-secondary">
          Statement
        </label>
        <Textarea
          id="memory-composer-text"
          rows={3}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="e.g., I prefer short answers with an example"
          autoFocus
        />
      </div>

      {!editingItem && (
        <div className="grid grid-cols-2 gap-3">
          <div>
            <span className="mb-1.5 block text-xs font-medium text-text-secondary">Kind</span>
            <Select value={kind} onValueChange={setKind}>
              <SelectTrigger aria-label="Memory kind">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {WRITABLE_MEMORY_KINDS.map((k) => (
                  <SelectItem key={k.value} value={k.value}>
                    {k.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="min-w-0">
            <div className="mb-1.5 flex items-center justify-between">
              <span className="text-xs font-medium text-text-secondary">Scope</span>
              {selectedSpace && <SensitivityBadge sensitivity={selectedSpace.sensitivity} />}
            </div>
            <MemoryScopeSelect
              value={scope}
              onChange={setScope}
              targets={targets}
              label="Memory scope"
            />
          </div>
        </div>
      )}
      {!editingItem && (selectedSpace || chosen.folderRoot) && (
        <p className="text-xxs break-all text-text-muted">
          {selectedSpace
            ? SENSITIVITY_META[normalizeSensitivity(selectedSpace.sensitivity)].description
            : `Can be used in chats about ${chosen.folderRoot} and the folders inside it.`}
        </p>
      )}

      <div className="grid grid-cols-2 gap-3">
        <div>
          <span className="mb-1.5 block text-xs font-medium text-text-secondary">
            Valid from <span className="font-normal text-text-muted">(optional)</span>
          </span>
          <DatePicker
            aria-label="Valid from"
            selected={dayToDate(validFrom)}
            onSelect={(d) => setValidFrom(dateToDay(d))}
            placeholder="Start date"
            className="w-full"
          />
        </div>
        <div>
          <span className="mb-1.5 block text-xs font-medium text-text-secondary">
            Valid until <span className="font-normal text-text-muted">(optional)</span>
          </span>
          <DatePicker
            aria-label="Valid until"
            selected={dayToDate(validUntil)}
            onSelect={(d) => setValidUntil(dateToDay(d))}
            minDate={dayToDate(validFrom) ?? new Date()}
            placeholder="End date"
            className="w-full"
          />
          <p className="mt-1 text-xxs text-text-muted">Used through the end of that day.</p>
        </div>
      </div>

      {endsBeforeStart && (
        <p role="alert" className="text-xs text-danger-fg">
          “Valid until” is before “Valid from”.
        </p>
      )}

      <div className="flex justify-end gap-2 pt-2">
        <Button type="button" variant="ghost" size="sm" onClick={onClose}>
          Cancel
        </Button>
        <Button
          type="submit"
          size="sm"
          disabled={
            !text.trim() ||
            (Boolean(editingItem) && !dirty) ||
            endsBeforeStart ||
            isPending
          }
        >
          {editingItem ? (isDateOnlyEdit ? 'Save dates' : 'Save correction') : 'Remember'}
        </Button>
      </div>
    </form>
  );
}
