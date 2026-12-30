import type { FC } from 'react';

import { SettingsRow } from '@/components/ui/layout/SettingsSection';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/primitives/select';
import type { ManualCollectionOption } from '@/features/files/hooks/useBatchFileImportSession';
import type { ConversationSpaceDto } from '@/types';

const NONE_SELECT_VALUE = '__none__';

export interface ImportScopeFieldsProps {
  selectedSpaceId: string;
  onSelectSpace: (spaceId: string) => void;
  spaces: ConversationSpaceDto[];
  spacesLoading: boolean;
  selectedCollectionId: string;
  onSelectCollection: (collectionId: string) => void;
  manualCollections: ManualCollectionOption[];
  collectionsError: Error | null;
  onRetryCollections: () => void;
  disabled: boolean;
}

export const ImportScopeFields: FC<ImportScopeFieldsProps> = ({
  selectedSpaceId,
  onSelectSpace,
  spaces,
  spacesLoading,
  selectedCollectionId,
  onSelectCollection,
  manualCollections,
  collectionsError,
  onRetryCollections,
  disabled,
}) => (
  <div className="mt-6 border-t border-border-subtle">
    <SettingsRow label="Add to space" htmlFor="batch-file-space-select">
      <Select
        value={selectedSpaceId || NONE_SELECT_VALUE}
        onValueChange={(value) => onSelectSpace(value === NONE_SELECT_VALUE ? '' : value)}
        disabled={disabled || spacesLoading}
      >
        <SelectTrigger id="batch-file-space-select" className="w-[220px]">
          <SelectValue placeholder="None" />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={NONE_SELECT_VALUE}>None</SelectItem>
          {spaces.map((space) => (
            <SelectItem key={space.id} value={space.id}>
              {space.icon ? `${space.icon} ` : ''}
              {space.name}
              {space.isArchived ? ' (archived)' : ''}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </SettingsRow>

    <SettingsRow
      label="Add to collection"
      htmlFor={manualCollections.length > 0 ? 'batch-file-collection-select' : undefined}
    >
      {manualCollections.length === 0 ? (
        collectionsError ? (
          <span role="alert" className="text-xs text-danger-fg">
            Collections unavailable: {collectionsError.message}{' '}
            <button type="button" className="underline" onClick={onRetryCollections}>
              Retry
            </button>
          </span>
        ) : (
          <span className="text-xs text-text-muted">No collections yet</span>
        )
      ) : (
        <Select
          value={selectedCollectionId || NONE_SELECT_VALUE}
          onValueChange={(value) => onSelectCollection(value === NONE_SELECT_VALUE ? '' : value)}
          disabled={disabled}
        >
          <SelectTrigger id="batch-file-collection-select" className="w-[220px]">
            <SelectValue placeholder="None" />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={NONE_SELECT_VALUE}>None</SelectItem>
            {manualCollections.map((collection) => (
              <SelectItem key={collection.id} value={collection.id}>
                {collection.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      )}
    </SettingsRow>
  </div>
);
