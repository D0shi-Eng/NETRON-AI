/**
 * الخلفية السينمائية (شبكة، توهج، خطوط مسح) وشاشة الافتتاح القصيرة.
 */

import { useEffect, useRef, useState } from 'react';

export function Backdrop({ scanlines = true }: { scanlines?: boolean }) {
  return (
    <div className="backdrop" aria-hidden>
      <div className="bd-glow" />
      <div className="bd-grid" />
      <div className="bd-hex" />
      {scanlines ? <div className="bd-scan" /> : null}
      <div className="bd-vignette" />
    </div>
  );
}

const INTRO_MS = 700;
const FADE_MS = 350;

/** افتتاح قصير بالاسم فقط: لا حالات أنظمة، فالنواة جاهزة أصلاً حين يظهر. */
export function Intro({ name, onDone }: { name: string; onDone: () => void }) {
  const [out, setOut] = useState(false);
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const fade = window.setTimeout(() => setOut(true), INTRO_MS);
    const end = window.setTimeout(() => done.current(), INTRO_MS + FADE_MS);
    return () => { window.clearTimeout(fade); window.clearTimeout(end); };
  }, []);
  return (
    <div className={`boot ${out ? 'out' : ''}`} onClick={onDone} aria-hidden>
      <div className="boot-core" />
      <h1>{name.toUpperCase()}</h1>
    </div>
  );
}
