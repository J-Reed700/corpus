/**
 * Hybrid search fuses two rankings, and its scores top out near 0.03. Shown as
 * they are, the best match would read as 3% relevant. A list like that is
 * scaled so its best match is 1; any other list is left alone.
 */
export function scaleFusedScores<Result extends { score: number }>(results: Result[]): Result[] {
  const best = results.reduce((highest, result) => Math.max(highest, result.score), 0);
  if (best <= 0 || best >= 0.1) return results;
  return results.map((result) => ({ ...result, score: result.score / best }));
}
