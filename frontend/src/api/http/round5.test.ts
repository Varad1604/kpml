import { describe, expect, it, vi } from 'vitest';
import { createHttpAdapter, toApiErrorFromResponse } from './httpAdapter';

/* Round 5: frontend contract for the new server rules. */

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function setup(res: Response) {
  const calls: { url: string; init: RequestInit; headers: Headers }[] = [];
  const fetch = vi.fn(async (url: string | URL | Request, init: RequestInit = {}) => {
    calls.push({ url: typeof url === 'string' ? url : url instanceof URL ? url.href : url.url, init, headers: new Headers(init.headers) });
    return res;
  });
  return { api: createHttpAdapter({ baseUrl: '/api/v1', timeoutMs: 5000, fetch, retryDelayMs: 0, onSessionExpired: vi.fn() }), calls };
}

describe('Round 5 http contract', () => {
  it('na-decision sends If-Match, Idempotency-Key and X-Requested-With', async () => {
    const { api, calls } = setup(json(200, { data: { id: 'p1' } }));
    await api.decideNotApplicable('p1', 'eway_bill', 'reject', 'Supplier must send e-way bill', { idempotencyKey: 'key-r5-1', expectedVersion: 4 });
    const c = calls[0]!;
    expect(c.url).toBe('/api/v1/document-packages/p1/items/eway_bill/na-decision');
    expect(c.init.method).toBe('POST');
    expect(c.headers.get('If-Match')).toBe('4');
    expect(c.headers.get('Idempotency-Key')).toBe('key-r5-1');
    expect(c.headers.get('X-Requested-With')).toBe('kpmpl-web');
    expect(JSON.parse(c.init.body as string)).toEqual({ decision: 'reject', note: 'Supplier must send e-way bill' });
  });

  it.each([
    [428, 'PRECONDITION_REQUIRED', 'VERSION_CONFLICT'],
    [409, 'VERSION_CONFLICT', 'VERSION_CONFLICT'],
    [409, 'NA_PENDING_APPROVAL', 'DOMAIN_RULE'],
    [429, 'RATE_LIMITED', 'DOMAIN_RULE'],
    [422, 'IDEMPOTENCY_KEY_REUSED', 'DOMAIN_RULE'],
    [422, 'WEIGHT_CORRECTION_NOT_ALLOWED', 'VALIDATION_FAILED'],
    [503, 'DATAMAN_UNAVAILABLE', 'NETWORK_UNAVAILABLE'],
    [403, 'PASSWORD_CHANGE_REQUIRED', 'FORBIDDEN'],
  ] as const)('maps %i %s to %s and keeps the server message', async (status, serverCode, code) => {
    const e = await toApiErrorFromResponse(json(status, { error: { code: serverCode, message: 'from server' } }));
    expect(e.code).toBe(code);
    expect(e.message).toBe('from server');
    expect(e.httpStatus).toBe(status);
  });

  it('a bare 428 falls back to a refresh prompt', async () => {
    const e = await toApiErrorFromResponse(new Response('', { status: 428 }));
    expect(e.code).toBe('VERSION_CONFLICT');
    expect(e.message).toMatch(/Refresh/);
  });
});
