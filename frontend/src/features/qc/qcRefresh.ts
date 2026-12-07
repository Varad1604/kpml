import { useEffect } from 'react';

const event = 'kpmpl-qc-updated';

export function notifyQcChange() {
  window.dispatchEvent(new Event(event));
  try { localStorage.setItem(event, String(Date.now())); } catch { /* Same-tab listeners still refresh. */ }
}

export function useQcRefresh(reload: () => void) {
  useEffect(() => {
    const storage = (e: StorageEvent) => { if (e.key === event) reload(); };
    window.addEventListener(event, reload);
    window.addEventListener('storage', storage);
    return () => {
      window.removeEventListener(event, reload);
      window.removeEventListener('storage', storage);
    };
  }, [reload]);
}
