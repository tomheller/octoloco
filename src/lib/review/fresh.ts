// What is new in what people wrote (U81). The backend says which entries are;
// reading them is noted up to the newest one that was on the screen.

/** The latest of GitHub's times; those of my own unsynced entries are finer and left out. */
export const newest = (times: readonly string[]): string | null =>
  times.filter((t) => /T\d\d:\d\d:\d\dZ$/.test(t)).sort().at(-1) ?? null;
