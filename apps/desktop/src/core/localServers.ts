/**
 * فحص الخوادم المحلية (Ollama وLM Studio وllama.cpp) مشترك بين اللوحات: طلب واحد كل 30 ثانية
 * ما دامت لوحة تعرضه، والنتيجة نفسها في كل مكان.
 */

import { useEffect, useState } from 'react';
import { detectProviders } from '../api';

const EVERY_MS = 30_000;
const listeners = new Set<(ids: string[] | null) => void>();
let current: string[] | null = null;
let timer: number | undefined;

async function probe() {
  const hits = await detectProviders().catch(() => []);
  current = hits.map((hit) => hit.id);
  listeners.forEach((notify) => notify(current));
}

/** معرّفات الخوادم التي ردّت فعلاً؛ null = الفحص الأول لم ينتهِ. */
export function useLocalServers(): string[] | null {
  const [ids, setIds] = useState(current);
  useEffect(() => {
    listeners.add(setIds);
    if (listeners.size === 1) {
      void probe();
      timer = window.setInterval(() => void probe(), EVERY_MS);
    }
    return () => {
      listeners.delete(setIds);
      if (listeners.size === 0) window.clearInterval(timer);
    };
  }, []);
  return ids;
}
