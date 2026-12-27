/**
 * عناصر الواجهة الأساسية بطابع نترون: لوحة بإطار هندسي، مقياس دائري، خط بياني، وأيقونات.
 * عناصر عرض فقط بلا حالة خاصة بالمجال.
 */

import type { ReactNode } from 'react';

const ICONS: Record<string, string> = {
  mic: 'M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zm-7 9a7 7 0 0 0 14 0M12 19v3',
  bolt: 'M13 2 4 14h7l-1 8 9-12h-7z',
  scan: 'M4 8V4h4M20 8V4h-4M4 16v4h4M20 16v4h-4M4 12h16',
  plus: 'M12 5v14M5 12h14',
  grid: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
  stop: 'M6 6h12v12H6z',
  hand: 'M8 11V5a1.5 1.5 0 0 1 3 0v5m0-6a1.5 1.5 0 0 1 3 0v6m0-4a1.5 1.5 0 0 1 3 0v7a6 6 0 0 1-6 6h-1a6 6 0 0 1-5-3l-2-4a1.5 1.5 0 0 1 2.5-1.5L8 14',
  chat: 'M4 5h16v11H8l-4 4z',
  tasks: 'M9 6h11M9 12h11M9 18h11M4 6l1 1 2-2M4 12l1 1 2-2M4 18l1 1 2-2',
  agents: 'M12 2l3 5-3 5-3-5zM5 13l3 5-3 4-3-4zM19 13l3 5-3 4-3-4zM9 7H5v6M15 7h4v6',
  cube: 'M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10',
  memory: 'M5 4h14v16H5zM9 4v16M15 4v16M5 10h14M5 14h14',
  wave: 'M2 12h2l2-6 3 12 3-9 2 6 2-3h6',
  cpu: 'M7 7h10v10H7zM10 10h4v4h-4zM9 2v5M15 2v5M9 17v5M15 17v5M2 9h5M2 15h5M17 9h5M17 15h5',
  gear: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1',
  send: 'M3 11 21 3l-8 18-2-8z',
  globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3.5 3 14.5 0 18M12 3c-3 3.5-3 14.5 0 18',
  shield: 'M12 3 4 6v6c0 5 3.5 8 8 9 4.5-1 8-4 8-9V6z',
  bell: 'M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 20a2 2 0 0 0 4 0',
  min: 'M5 12h14',
  close: 'M6 6l12 12M18 6 6 18',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  terminal: 'M4 5h16v14H4zM7 9l3 3-3 3M12 15h5',
  sparkle: 'M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z',
  check: 'M5 12l5 5L20 7',
  folder: 'M3 6h6l2 2h10v11H3z',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',
  edit: 'M4 20h4L19 9l-4-4L4 16zM14 6l4 4',
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4',
  chevron: 'M9 6l6 6-6 6',
  image: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 9.5a1.5 1.5 0 1 0 0-.01',
  screen: 'M3 4h18v12H3zM8 20h8M12 16v4',
};

export function Icon({ name, size = 16 }: { name: string; size?: number }) {
  return (
    <svg className="ico" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.6} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d={ICONS[name] ?? ICONS.sparkle} />
    </svg>
  );
}

/** لوحة HUD بزوايا مشطوفة وعنوان وشريط إجراءات اختياري. */
export function Panel(props: { title?: ReactNode; aside?: ReactNode; className?: string; children: ReactNode; tone?: 'danger' }) {
  return (
    <section className={`panel ${props.tone ?? ''} ${props.className ?? ''}`}>
      <i className="corner tl" /><i className="corner tr" /><i className="corner bl" /><i className="corner br" />
      {props.title || props.aside ? (
        <header className="panel-head">
          <h3>{props.title}</h3>
          {props.aside ? <div className="panel-aside">{props.aside}</div> : null}
        </header>
      ) : null}
      <div className="panel-body">{props.children}</div>
    </section>
  );
}

/** مقياس دائري بنسبة مئوية. */
export function Ring({ value, size = 120, label, sub }: { value: number; size?: number; label?: string; sub?: string }) {
  const r = size / 2 - 8;
  const c = 2 * Math.PI * r;
  const v = Math.max(0, Math.min(100, value));
  return (
    <div className="ring" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`}>
        <circle cx={size / 2} cy={size / 2} r={r + 5} className="ring-ticks" strokeDasharray="1 5" />
        <circle cx={size / 2} cy={size / 2} r={r} className="ring-track" />
        <circle cx={size / 2} cy={size / 2} r={r} className="ring-value" strokeDasharray={`${(v / 100) * c} ${c}`} transform={`rotate(-90 ${size / 2} ${size / 2})`} />
      </svg>
      <div className="ring-text">
        <b>{Math.round(v)}<small>%</small></b>
        {label ? <span>{label}</span> : null}
        {sub ? <em>{sub}</em> : null}
      </div>
    </div>
  );
}

/** خط بياني صغير لسلسلة زمنية. */
export function Sparkline({ points, height = 36, max }: { points: number[]; height?: number; max?: number }) {
  const width = 200;
  const data = points.length > 1 ? points : [0, 0];
  const top = max ?? Math.max(1, ...data);
  const step = width / (data.length - 1);
  const path = data.map((p, i) => `${i ? 'L' : 'M'}${(i * step).toFixed(1)},${(height - (p / top) * (height - 2) - 1).toFixed(1)}`).join(' ');
  return (
    <svg className="spark" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" style={{ height }}>
      <path d={`${path} L${width},${height} L0,${height} Z`} className="spark-fill" />
      <path d={path} className="spark-line" />
    </svg>
  );
}

/** شريط تقدم أفقي. */
export function Bar({ value, tone }: { value: number; tone?: 'warn' | 'ok' }) {
  return (
    <div className={`bar ${tone ?? ''}`}>
      <i style={{ width: `${Math.max(0, Math.min(100, value))}%` }} />
    </div>
  );
}

/** نقطة حالة ملونة. */
export function Dot({ on }: { on: boolean }) {
  return <i className={`dot ${on ? 'on' : 'off'}`} />;
}

/** موجة صوتية متحركة مرتبطة بمستوى الصوت. */
export function VoiceWave({ level, active, bars = 32 }: { level: number; active: boolean; bars?: number }) {
  return (
    <div className={`vwave ${active ? 'active' : ''}`}>
      {Array.from({ length: bars }, (_, i) => {
        const shape = Math.sin((i / bars) * Math.PI);
        const h = active ? 12 + shape * (30 + level * 120) : 4 + shape * 6;
        return <i key={i} style={{ height: `${Math.min(100, h)}%`, animationDelay: `${(i % 8) * 0.07}s` }} />;
      })}
    </div>
  );
}
