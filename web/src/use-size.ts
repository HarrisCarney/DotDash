import { useCallback, useState } from "react";

type Size = { width: number; height: number };

/** The size of an element in whole CSS pixels, for drawings that need numbers. Null until measured. */
export const useSize = () => {
  const [size, setSize] = useState<Size | null>(null);
  // A callback, not an effect, so it also works for elements that appear later.
  const ref = useCallback((element: HTMLElement | null) => {
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setSize({ width: Math.floor(width), height: Math.floor(height) });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size] as const;
};
