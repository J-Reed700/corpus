export const dashboardKeys = {
  all: ['dashboard'] as const,
  byJournal: (preferredJournalSpaceId: string | null) =>
    ['dashboard', preferredJournalSpaceId] as const,
};
