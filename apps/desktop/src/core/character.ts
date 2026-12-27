/**
 * تخزين الشخصية ثلاثية الأبعاد المخصصة (‎.glb‎) في IndexedDB داخل النافذة.
 * الملف يبقى على جهاز المستخدم فقط ولا يُرسل لأي خدمة.
 */

import { useCallback, useEffect, useState } from 'react';

const DB = 'netron-ui';
const STORE = 'assets';
const KEY = 'character.glb';

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function tx<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const req = run(db.transaction(STORE, mode).objectStore(STORE));
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export interface CharacterControl {
  url: string | null;
  name: string;
  save: (file: File) => Promise<void>;
  clear: () => Promise<void>;
}

/** يعيد رابط كائن للشخصية المخزنة (إن وُجدت) مع حفظها وحذفها. */
export function useCharacter(): CharacterControl {
  const [blob, setBlob] = useState<Blob | null>(null);
  const [name, setName] = useState('');
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    tx<{ blob: Blob; name: string } | undefined>('readonly', (s) => s.get(KEY))
      .then((item) => {
        if (item) {
          setBlob(item.blob);
          setName(item.name);
        }
      })
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    if (!blob) return setUrl(null);
    const next = URL.createObjectURL(blob);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [blob]);

  const save = useCallback(async (file: File) => {
    await tx('readwrite', (s) => s.put({ blob: file, name: file.name }, KEY));
    setBlob(file);
    setName(file.name);
  }, []);

  const clear = useCallback(async () => {
    await tx('readwrite', (s) => s.delete(KEY));
    setBlob(null);
    setName('');
  }, []);

  return { url, name, save, clear };
}
