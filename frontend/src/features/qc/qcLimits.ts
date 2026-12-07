import { useEffect, useState } from 'react';
import { config } from '../../config';

/** U7 / V-2: QC spec limits from GET /config/policies (plant default until PO limits come from DataMan). */
export interface QcLimits { moisture: number; impurity: number }
export const DEFAULT_QC_LIMITS: QcLimits = { moisture: 7.5, impurity: 10 };

export function useQcLimits(): QcLimits {
  const [limits, setLimits] = useState<QcLimits>(DEFAULT_QC_LIMITS);
  useEffect(() => {
    let alive = true;
    if (config.isMock) return () => { alive = false; };
    const base = config.apiBaseUrl.replace(/\/$/, '');
    fetch(`${base}/config/policies`, { credentials: 'include' })
      .then((r) => (r.ok ? r.json() : null))
      .then((body) => {
        const q = (body?.data ?? body)?.qcLimits;
        const m = Number(q?.moisture?.maxPercent);
        const i = Number(q?.impurity?.maxPercent);
        if (alive && Number.isFinite(m) && Number.isFinite(i)) setLimits({ moisture: m, impurity: i });
      })
      .catch(() => undefined);
    return () => { alive = false; };
  }, []);
  return limits;
}

/** Limit for a reading code, or null when the code has no band. */
export function limitFor(code: string, limits: QcLimits): number | null {
  return code === 'moisture' ? limits.moisture : code === 'impurity' ? limits.impurity : null;
}

export function isAboveLimit(code: string, value: string, limits: QcLimits): boolean {
  const max = limitFor(code, limits);
  const v = Number(value);
  return max !== null && Number.isFinite(v) && v > max;
}
