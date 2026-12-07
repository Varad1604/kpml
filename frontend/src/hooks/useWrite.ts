import { useCallback, useRef, useState } from 'react';
import { toApiError, type ApiError } from '../api';
import { newIdempotencyKey } from '../lib/format';

/**
 * One place for write behaviour on every screen:
 *  - blocks double clicks (one write at a time),
 *  - reuses the same idempotency key ONLY to retry the very same request after a network error
 *    or timeout (the server may have saved it, so a replay is the safe retry),
 *  - never reports success unless the adapter returned one.
 *
 * F-11 (v0.8.4): a key is bound to its request. It is replaced when
 *  - the request changes (pass `fingerprint`: the body and expected version, any JSON value),
 *  - the server answered with a definite error (the server stores only successes, so a new key
 *    is safe and the old one could only ever produce "key reused with different data"),
 *  - the record reloads (`forget()`), e.g. after a VERSION_CONFLICT reload.
 */
export type WriteResult<T> = { ok: true; data: T } | { ok: false; error: ApiError | null };

/** Stable text for a fingerprint (object keys sorted), so equal requests compare equal. */
export function fingerprintOf(value: unknown): string {
  const norm = (v: unknown): unknown => (Array.isArray(v) ? v.map(norm) : v && typeof v === 'object'
    ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, norm((v as Record<string, unknown>)[k])])) : v);
  return JSON.stringify(norm(value ?? null));
}

/** Pure key policy (unit-tested): reuse only for the same request after an unanswered attempt. */
export function nextKey(previous: { key: string; fp: string } | undefined, fp: string, mint: () => string): { key: string; fp: string } {
  return previous && previous.fp === fp ? previous : { key: mint(), fp };
}
export const isUnanswered = (e: ApiError) => e.code === 'NETWORK_UNAVAILABLE';

export function useWrite() {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const keys = useRef<Record<string, { key: string; fp: string }>>({});
  const inFlight = useRef(false);

  const run = useCallback(async <T,>(tag: string, fn: (idempotencyKey: string) => Promise<T>, fingerprint?: unknown): Promise<WriteResult<T>> => {
    if (inFlight.current) return { ok: false, error: null };
    inFlight.current = true;
    const entry = nextKey(keys.current[tag], fingerprintOf(fingerprint), newIdempotencyKey);
    keys.current[tag] = entry;
    setBusy(tag);
    setError(null);
    try {
      const data = await fn(entry.key);
      delete keys.current[tag];
      return { ok: true, data };
    } catch (e) {
      const err = toApiError(e);
      if (!isUnanswered(err)) delete keys.current[tag];
      setError(err);
      return { ok: false, error: err };
    } finally {
      inFlight.current = false;
      setBusy(null);
    }
  }, []);

  /** Drop every pending key (call when the record reloads). */
  const forget = useCallback(() => { keys.current = {}; }, []);

  return { busy, error, setError, run, forget };
}
