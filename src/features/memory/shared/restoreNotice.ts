/**
 * Said after a restore that brought memories back for no chat to use. Shared as
 * before, more people could have read them, so the user decides where they apply.
 */
export function restoredUnusedNote(count: number): string {
  return count === 1
    ? 'It is private for now: no chat uses it until you choose its sharing scope.'
    : `${count} are private for now: no chat uses them until you choose their sharing scope.`;
}
