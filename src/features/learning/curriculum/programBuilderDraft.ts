import type { LearningDocumentSelection } from '@/features/learning/sources/LearningDocumentPicker';
import { clearDraft } from '@/shared/drafts/drafts';

/** What the course builder keeps while you are away from it, until a course is made from it. */
export const programBuilderDraftKeys = {
  goal: 'course-builder:goal',
  prior: 'course-builder:prior',
  urls: 'course-builder:urls',
  depth: 'course-builder:depth',
  minutes: 'course-builder:minutes',
  documents: 'course-builder:documents',
} as const;

function isDocumentSelection(value: unknown): value is LearningDocumentSelection {
  return typeof value === 'object' && value !== null
    && 'id' in value && typeof value.id === 'string'
    && 'title' in value && typeof value.title === 'string'
    && 'spaceName' in value && typeof value.spaceName === 'string';
}

/** The chosen documents a draft holds; none when it cannot be read. */
export function parseDocumentsDraft(draft: string): LearningDocumentSelection[] {
  if (!draft) return [];
  try {
    const parsed: unknown = JSON.parse(draft);
    return Array.isArray(parsed) ? parsed.filter(isDocumentSelection) : [];
  } catch {
    return [];
  }
}

export function clearProgramBuilderDraft(): void {
  for (const key of Object.values(programBuilderDraftKeys)) clearDraft(key);
}
