import type { Page, ReceivingVisit, VisitListQuery } from '../domain/types';
import type { ReceivingApi } from './ReceivingApi';

/**
 * F-14 (v0.8.4): work queues, package creation and Home counts read EVERY visit, not just the
 * first 500. Pages through GET /receiving-visits (pageSize 500, the backend maximum) until
 * `total` is reached. `complete` is false only if the safety cap (maxPages) stopped it early —
 * screens then say "Showing N of M".
 */
export const PAGE_SIZE = 500;
/** Work lists follow the trucks of the last few days, not all of DataMan's history. */
export const WORK_WINDOW_DAYS = 7;

/** Trucks that arrived in the last `days` days, newest arrival first. */
export async function listRecentVisits(source: Pick<ReceivingApi, 'listVisits'>, query: Omit<VisitListQuery, 'page' | 'pageSize' | 'sinceDays'> = {}, days = WORK_WINDOW_DAYS, maxPages = 6) {
  return listAllVisits(source, { ...query, sinceDays: days }, maxPages);
}

export async function listAllVisits(source: Pick<ReceivingApi, 'listVisits'>, query: Omit<VisitListQuery, 'page' | 'pageSize'> = {}, maxPages = 40):
  Promise<Page<ReceivingVisit> & { complete: boolean }> {
  const data: ReceivingVisit[] = [];
  let total = 0;
  for (let page = 1; page <= maxPages; page++) {
    const r = await source.listVisits({ ...query, page, pageSize: PAGE_SIZE });
    total = r.total;
    data.push(...r.data);
    if (!r.data.length || data.length >= total) break;
  }
  return { data, page: 1, pageSize: data.length, total, complete: data.length >= total };
}
