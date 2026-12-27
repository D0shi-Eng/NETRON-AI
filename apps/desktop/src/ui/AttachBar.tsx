/**
 * أدوات المرفقات لحقل الإدخال: زر اختيار صورة، معاينات قابلة للحذف،
 * وزر «رؤية الشاشة» يظهر أثناء المحادثة الحية فقط.
 */

import { useRef } from 'react';
import type { AttachmentControl } from '../core/attachments';
import type { LiveControl } from '../core/useLive';
import { t, type Lang } from '../i18n';
import { Icon } from './primitives';

export function AttachButton({ attachments, lang }: { attachments: AttachmentControl; lang: Lang }) {
  const input = useRef<HTMLInputElement>(null);
  const label = t(lang, 'attachImage');
  return (
    <>
      <button type="button" className="btn ghost attach-btn" onClick={() => input.current?.click()} title={label} aria-label={label}>
        <Icon name="image" />
      </button>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif,image/bmp"
        multiple
        hidden
        onChange={(event) => {
          void attachments.add(Array.from(event.target.files ?? []));
          // نفس الملف يمكن اختياره مرة ثانية
          event.target.value = '';
        }}
      />
    </>
  );
}

export function ScreenButton({ live, lang }: { live: LiveControl; lang: Lang }) {
  if (!live.running) return null;
  const label = t(lang, live.screen ? 'screenStop' : 'screenShare');
  return (
    <button type="button" className={`btn ghost screen-btn ${live.screen ? 'on' : ''}`} onClick={() => void live.toggleScreen()} title={label} aria-label={label} aria-pressed={live.screen}>
      <Icon name="screen" />
    </button>
  );
}

export function AttachTray({ attachments, lang }: { attachments: AttachmentControl; lang: Lang }) {
  if (attachments.items.length === 0) return null;
  return (
    <div className="attach-tray">
      {attachments.items.map((item) => (
        <figure key={item.id} className="attach-thumb" title={item.name}>
          <img src={item.preview} alt={item.name} />
          <button type="button" onClick={() => attachments.remove(item.id)} aria-label={t(lang, 'removeImage')}>
            <Icon name="close" size={11} />
          </button>
        </figure>
      ))}
    </div>
  );
}

/** معاينات الصور داخل رسالة مرسلة. */
export function MessageImages({ images }: { images?: string[] }) {
  if (!images?.length) return null;
  return (
    // span لا div: تُعرض داخل <p> في المحادثة المختصرة (div داخل p غير صالح في HTML)
    <span className="msg-images">
      {images.map((src, i) => <img key={i} src={src} alt="" />)}
    </span>
  );
}
