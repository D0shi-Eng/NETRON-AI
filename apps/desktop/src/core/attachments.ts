/**
 * مرفقات الصور في المحادثة والشاشة الرئيسية: اختيار ملف، لصق (Ctrl+V)، أو سحب وإفلات.
 * كل صورة تُصغَّر قبل الإرسال (أطول ضلع ≤ 1600px) وتُرمَّز JPEG، فتبقى خفيفة على أي مزوّد.
 */

import { useCallback, useEffect, useState } from 'react';
import { imageFile } from '../api';

export interface Attachment {
  id: string;
  /** ما يُرسل للنواة: base64 بلا بادئة. */
  mime: string;
  data: string;
  /** معاينة مصغّرة للعرض (data URL). */
  preview: string;
  name: string;
}

export const MAX_ATTACHMENTS = 6;
export const MAX_SIDE = 1600;
const ACCEPTED = ['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/bmp'];

/** أبعاد التصغير مع الحفاظ على النسبة؛ لا تكبير. */
export function fitSize(width: number, height: number, max = MAX_SIDE): { width: number; height: number } {
  if (width <= 0 || height <= 0) return { width: 0, height: 0 };
  const scale = Math.min(1, max / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** حدث نافذة يحمل مسار صورة أُفلتت (من مُفلت تاوري الأصلي). من يقبلها يستدعي preventDefault؛ وإلا فلا حقل في الصفحة يستقبلها. */
export const ATTACH_EVENT = 'netron-attach-image';

export function isImagePath(path: string): boolean {
  return /\.(png|jpe?g|webp|gif|bmp)$/i.test(path.trim());
}

/** base64 من النواة → ملف يمر بنفس مسار التصغير. */
export function fileFromBase64(mime: string, data: string, name: string): File {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return new File([bytes], name, { type: mime });
}

export function isImageFile(file: { type: string }): boolean {
  return ACCEPTED.includes(file.type.toLowerCase());
}

/** يفصل data URL إلى (mime, base64). */
export function splitDataUrl(url: string): { mime: string; data: string } | null {
  const match = /^data:([^;,]+);base64,(.+)$/.exec(url);
  return match ? { mime: match[1].toLowerCase(), data: match[2] } : null;
}

function loadImage(url: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('This image could not be read.'));
    img.src = url;
  });
}

/** يحوّل ملف صورة إلى مرفق مصغّر بصيغة JPEG (PNG للصور الشفافة الصغيرة يبقى PNG). */
export async function prepareImage(file: File): Promise<Attachment> {
  if (!isImageFile(file)) throw new Error(`Unsupported file: ${file.name || file.type}`);
  const source = URL.createObjectURL(file);
  try {
    const img = await loadImage(source);
    const { width, height } = fitSize(img.naturalWidth, img.naturalHeight);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas is not available.');
    const keepPng = file.type === 'image/png' && file.size < 400_000 && width === img.naturalWidth;
    if (!keepPng) {
      // خلفية بيضاء: الشفافية تصبح سوداء في JPEG
      ctx.fillStyle = '#ffffff';
      ctx.fillRect(0, 0, width, height);
    }
    ctx.drawImage(img, 0, 0, width, height);
    const url = keepPng ? canvas.toDataURL('image/png') : canvas.toDataURL('image/jpeg', 0.86);
    const parts = splitDataUrl(url);
    if (!parts) throw new Error('Image encoding failed.');
    return { id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`, ...parts, preview: url, name: file.name || 'image' };
  } finally {
    URL.revokeObjectURL(source);
  }
}

/** صور من حافظة اللصق. */
export function imageFiles(list: DataTransferItemList | FileList | null | undefined): File[] {
  if (!list) return [];
  const out: File[] = [];
  for (const item of Array.from(list as ArrayLike<DataTransferItem | File>)) {
    const file = item instanceof File ? item : item.kind === 'file' ? item.getAsFile() : null;
    if (file && isImageFile(file)) out.push(file);
  }
  return out;
}

export interface AttachmentControl {
  items: Attachment[];
  add: (files: File[]) => Promise<void>;
  remove: (id: string) => void;
  clear: () => void;
  /** يلتقط الصور الملصقة؛ يترك لصق النص يعمل كالمعتاد. */
  onPaste: (event: React.ClipboardEvent) => void;
}

/** `acceptDrops`: هذا الحقل يستقبل الصور المُفلتة على النافذة (الحقل الظاهر فقط). */
export function useAttachments(onError: (message: string) => void, acceptDrops = true): AttachmentControl {
  const [items, setItems] = useState<Attachment[]>([]);
  const add = useCallback(async (files: File[]) => {
    for (const file of files) {
      try {
        const prepared = await prepareImage(file);
        setItems((prev) => (prev.length >= MAX_ATTACHMENTS ? prev : [...prev, prepared]));
      } catch (err) {
        onError(err instanceof Error ? err.message : String(err));
      }
    }
  }, [onError]);
  const remove = useCallback((id: string) => setItems((prev) => prev.filter((item) => item.id !== id)), []);
  const clear = useCallback(() => setItems([]), []);
  const onPaste = useCallback((event: React.ClipboardEvent) => {
    const files = imageFiles(event.clipboardData?.items);
    if (files.length) {
      event.preventDefault();
      void add(files);
    }
  }, [add]);
  useEffect(() => {
    if (!acceptDrops) return;
    const onAttach = (event: Event) => {
      event.preventDefault();
      const path = String((event as CustomEvent).detail ?? '');
      const name = path.split(/[\\/]/).pop() || 'image';
      void imageFile(path)
        .then((image) => add([fileFromBase64(image.mime, image.data, name)]))
        .catch((err) => onError(err instanceof Error ? err.message : String(err)));
    };
    window.addEventListener(ATTACH_EVENT, onAttach);
    return () => window.removeEventListener(ATTACH_EVENT, onAttach);
  }, [acceptDrops, add, onError]);
  return { items, add, remove, clear, onPaste };
}
