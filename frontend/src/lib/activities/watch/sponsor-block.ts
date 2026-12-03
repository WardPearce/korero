export interface SponsorSegment {
  start: number;
  end: number;
  videoDuration: number;
}

export async function loadSponsors(videoId: string): Promise<SponsorSegment[]> {
  // The SDK's private hash lookup uses Node crypto. Its public lookup works in the browser.
  const { SponsorBlock, ResponseError } = await import("sponsorblock-api");
  const client = new SponsorBlock(""); // Read-only lookups don't send a user ID.
  try {
    return (await client.getSegments(videoId, ["sponsor"]))
      .filter(({ category, startTime, endTime, videoDuration }) => category === "sponsor" &&
        Number.isFinite(startTime) && Number.isFinite(endTime) && Number.isFinite(videoDuration ?? 0) &&
        startTime >= 0 && endTime > startTime && (videoDuration ?? 0) >= 0)
      .map(({ startTime, endTime, videoDuration }) => ({ start: startTime, end: endTime, videoDuration: videoDuration ?? 0 }))
      .sort((left, right) => left.start - right.start);
  } catch (error) {
    if (error instanceof ResponseError && error.status === 404) return [];
    throw error;
  }
}

export function sponsorAt(segments: readonly SponsorSegment[], position: number, duration: number) {
  let skip: { start: number; end: number } | undefined;
  for (const { start, end, videoDuration } of segments) {
    if (start > (skip?.end ?? position)) break;
    if (start >= duration || (videoDuration > 0 && Math.abs(duration - videoDuration) > 1)) continue;
    if (skip) skip.end = Math.min(duration, Math.max(skip.end, end));
    else if (position < end && position < duration) skip = { start, end: Math.min(duration, end) };
  }
  return skip;
}
