import { readIcon } from "./api";

export type AppPicture = {
  url: string;
  /** For a program's icon: the colour it is mostly made of. Game covers have none, they fill the key. */
  tint?: string;
  /** The program only has a tiny icon: scale it up as crisp pixels. */
  tiny?: boolean;
};

/** Loads the picture for an app: a wide game cover as it is, or a program's icon without its empty margin. */
export const loadPicture = async (index: number): Promise<AppPicture> => {
  const blob = await readIcon(index);
  if (blob.type !== "image/png") return { url: URL.createObjectURL(blob) };

  const image = new Image();
  image.src = URL.createObjectURL(blob);
  await image.decode();
  URL.revokeObjectURL(image.src);
  const { naturalWidth: w, naturalHeight: h } = image;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const context = canvas.getContext("2d", { willReadFrequently: true })!;
  context.drawImage(image, 0, 0);
  const { data } = context.getImageData(0, 0, w, h);

  // Find the drawn part, and count colours in coarse steps, favouring vivid ones over greys.
  let [left, top, right, bottom] = [w, h, -1, -1];
  const counts = new Map<number, [score: number, n: number, r: number, g: number, b: number]>();
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3] < 24) continue;
    const x = (i / 4) % w;
    const y = Math.floor(i / 4 / w);
    left = Math.min(left, x);
    right = Math.max(right, x);
    top = Math.min(top, y);
    bottom = Math.max(bottom, y);
    const [r, g, b] = [data[i], data[i + 1], data[i + 2]];
    const bucket = ((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5);
    const sum = counts.get(bucket) ?? [0, 0, 0, 0, 0];
    sum[0] += 0.15 + (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
    sum[1]++;
    sum[2] += r;
    sum[3] += g;
    sum[4] += b;
    counts.set(bucket, sum);
  }
  if (right < 0) throw new Error("empty icon");
  const [, n, r, g, b] = [...counts.values()].reduce((best, c) => (c[0] > best[0] ? c : best));

  const cropped = document.createElement("canvas");
  cropped.width = right - left + 1;
  cropped.height = bottom - top + 1;
  cropped.getContext("2d")!.drawImage(canvas, -left, -top);
  return { url: cropped.toDataURL(), tiny: cropped.width <= 64, tint: `rgb(${[r, g, b].map((v) => Math.round(v / n)).join(" ")})` };
};
