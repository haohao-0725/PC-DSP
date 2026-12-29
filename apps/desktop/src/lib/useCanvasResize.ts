import { useEffect, useState, type RefObject } from 'react';

/**
 * Triggers a lightweight re-render tick whenever the target canvas changes layout size
 * (window resize, UI zoom scale change, or collapsible panel toggle) so HiDPI canvases
 * stay razor-sharp and pointer hit-testing coordinates stay aligned.
 */
export function useCanvasResize(ref: RefObject<HTMLCanvasElement | null>): number {
  const [tick, setTick] = useState(0);

  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => {
      setTick((t) => (t + 1) % 1_000_000);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);

  return tick;
}
