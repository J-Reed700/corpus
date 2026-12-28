import {
  Select,
  SelectContent,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from '@/components/ui';
import {
  courseScope,
  folderScope,
  type MemoryTargets,
  type ScopeValue,
  spaceScope,
} from '@/features/memory/shared/memoryTargets';

interface MemoryScopeSelectProps {
  /** What is chosen; empty shows the placeholder. */
  value: ScopeValue | '';
  onChange: (value: ScopeValue) => void;
  targets: MemoryTargets;
  label: string;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  /** What keeping a memory to its own chat is called here, where that is offered. */
  conversationLabel?: string;
  /** Shown for a `value` the lists do not hold: an archived space, or a scope nobody can choose. */
  missingLabel?: string;
}

/** Who can use a memory: every chat, one project, one space, one course, or its own chat. */
export function MemoryScopeSelect({
  value,
  onChange,
  targets,
  label,
  placeholder,
  disabled,
  className,
  conversationLabel,
  missingLabel,
}: MemoryScopeSelectProps) {
  const { spaces, folders, courses } = targets;
  const offered = new Set<ScopeValue>([
    'personal',
    ...(conversationLabel ? ['conversation'] : []),
    ...folders.map((folder) => folderScope(folder.root)),
    ...spaces.map((space) => spaceScope(space.spaceId)),
    ...courses.map((course) => courseScope(course.programId)),
  ]);
  return (
    <Select value={value} disabled={disabled} onValueChange={onChange}>
      <SelectTrigger aria-label={label} className={className}>
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent className="max-w-[min(28rem,90vw)]">
        <SelectItem value="personal">Personal (all conversations)</SelectItem>
        {conversationLabel && <SelectItem value="conversation">{conversationLabel}</SelectItem>}
        {value !== '' && !offered.has(value) && (
          <SelectItem value={value} disabled>
            {missingLabel ?? 'Unknown'}
          </SelectItem>
        )}
        {folders.length > 0 && <SelectSeparator />}
        {folders.map((folder) => (
          <SelectItem key={folder.root} value={folderScope(folder.root)} title={folder.root}>
            Project: {folder.name} <span className="text-text-muted">{folder.root}</span>
          </SelectItem>
        ))}
        {spaces.length > 0 && <SelectSeparator />}
        {spaces.map((space) => (
          <SelectItem key={space.spaceId} value={spaceScope(space.spaceId)}>
            Space: {space.spaceName}
          </SelectItem>
        ))}
        {courses.length > 0 && <SelectSeparator />}
        {courses.map((course) => (
          <SelectItem key={course.programId} value={courseScope(course.programId)}>
            Course: {course.title}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
