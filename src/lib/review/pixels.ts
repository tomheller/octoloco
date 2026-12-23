// Pixel comparison of two images, as RGBA bytes of the same size. Pure.

/** The most pixels compared; more would freeze the window. */
export const MAX_PIXELS = 24_000_000;

export interface PixelDiff {
  /** The new image faded to grey, with every differing pixel in the mark colour. */
  out: Uint8ClampedArray<ArrayBuffer>;
  changed: number;
}

const MARK = [255, 0, 128] as const;

/** `tolerance` is 0 (any difference) to 1 (nothing differs): the largest channel difference let through. */
export function pixelDiff(a: Uint8ClampedArray, b: Uint8ClampedArray, tolerance: number): PixelDiff {
  const out = new Uint8ClampedArray(b.length);
  const limit = tolerance * 255;
  let changed = 0;
  for (let i = 0; i < b.length; i += 4) {
    const aa = a[i + 3] / 255;
    const ba = b[i + 3] / 255;
    // Colours weighted by alpha: two fully transparent pixels are equal whatever they hold.
    const d = Math.max(
      Math.abs(a[i] * aa - b[i] * ba),
      Math.abs(a[i + 1] * aa - b[i + 1] * ba),
      Math.abs(a[i + 2] * aa - b[i + 2] * ba),
      Math.abs(a[i + 3] - b[i + 3]),
    );
    if (d > limit) {
      changed++;
      out[i] = MARK[0];
      out[i + 1] = MARK[1];
      out[i + 2] = MARK[2];
      out[i + 3] = 255;
    } else {
      const grey = b[i] * 0.3 + b[i + 1] * 0.59 + b[i + 2] * 0.11;
      out[i] = out[i + 1] = out[i + 2] = grey;
      out[i + 3] = b[i + 3] * 0.25;
    }
  }
  return { out, changed };
}

/** A share of pixels in words: never "0%" for a real difference. */
export function share(changed: number, total: number): string {
  if (changed === 0 || total === 0) return "0%";
  const p = (changed / total) * 100;
  return p < 0.01 ? "under 0.01%" : `${p < 1 ? p.toFixed(2) : p.toFixed(1)}%`;
}
