/**
 * حقل نص يُعتمد عند مغادرته أو بضغط Enter، لا مع كل حرف: للعناوين والمعرّفات التي لا معنى لنصفها
 * (كان نصف معرف تيليجرام أو نصف رابط يُحفظ أثناء الكتابة). Esc يعيد القيمة المحفوظة.
 */

import { useEffect, useRef, useState } from 'react';

interface Props {
  value: string;
  /** يعيد رسالة خطأ لإبقاء النص للتصحيح، أو لا شيء عند القبول. */
  onCommit: (text: string) => string | void;
  ariaLabel?: string;
  className?: string;
  placeholder?: string;
  dir?: 'ltr' | 'auto';
}

export function DraftField({ value, onCommit, ariaLabel, className, placeholder, dir = 'ltr' }: Props) {
  const [text, setText] = useState(value);
  const [error, setError] = useState('');
  const skip = useRef(false);
  useEffect(() => { setText(value); setError(''); }, [value]);
  const commit = () => {
    if (skip.current) { skip.current = false; return; }
    if (text.trim() === value) { setText(value); setError(''); return; }
    setError(onCommit(text.trim()) || '');
  };
  return (
    <>
      <input
        className={className} dir={dir} value={text} placeholder={placeholder} aria-label={ariaLabel} aria-invalid={Boolean(error)}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); }
          if (e.key === 'Escape') { skip.current = true; setText(value); setError(''); e.currentTarget.blur(); }
        }}
      />
      {error ? <span className="field-error" role="alert">{error}</span> : null}
    </>
  );
}
