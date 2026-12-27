/**
 * المحادثة الحية بـ Google Gemini Live داخل التطبيق: مفتاح Google AI Studio، الصوت،
 * تشغيل وإيقاف، والنص الحي. أثناء الجلسة يتوقف الاستماع الدائم حتى لا يتنازعا الميكروفون.
 * ما يطلبه المستخدم من مهام يُفوَّض لوكيل نترون ويُنفَّذ فعلاً ثم يُقرأ ناتجه بالصوت.
 */

import type { LiveControl } from '../../core/useLive';
import { t, type Lang } from '../../i18n';
import type { NetronSettings } from '../../shared';
import { DraftField } from '../../ui/DraftField';
import { Icon, Panel } from '../../ui/primitives';
import './voice.css';

/** أصوات Gemini Live الجاهزة. */
const GEMINI_VOICES = ['Charon', 'Puck', 'Kore', 'Fenrir', 'Aoede', 'Leda', 'Orus', 'Zephyr'];

interface Props { lang: Lang; settings: NetronSettings; live: LiveControl; onSave: (next: NetronSettings) => void }

export function LivePanel({ lang, settings, live, onSave }: Props) {
  const set = (part: Partial<NetronSettings['live']>) => onSave({ ...settings, live: { ...settings.live, ...part } });
  return (
    <Panel title={t(lang, 'liveTitle')} className="live-panel" aside={<span className={`tag ${live.running ? 'ok' : ''}`}>{live.running ? t(lang, 'liveOn') : t(lang, 'ready')}</span>}>
      <p className="muted small">{t(lang, 'liveSub')}</p>
      <div className="live-grid">
        <label className="field">{t(lang, 'liveVoice')}
          <select value={settings.live.geminiVoice} onChange={(e) => set({ geminiVoice: e.target.value })} dir="ltr">
            {GEMINI_VOICES.map((v) => <option key={v} value={v}>{v}</option>)}
          </select>
        </label>
        <label className="field">{t(lang, 'liveModel')}
          <DraftField value={settings.live.geminiModel} onCommit={(geminiModel) => (geminiModel ? set({ geminiModel }) : t(lang, 'modelRequired'))} />
        </label>
        <button className={`btn live-btn ${live.running ? 'stop' : ''}`} disabled={live.starting} onClick={() => void (live.running ? live.stop() : live.start())}>
          <Icon name={live.running ? 'stop' : 'mic'} /> {live.running ? t(lang, 'liveStop') : live.starting ? t(lang, 'liveStarting') : t(lang, 'liveStart')}
        </button>
      </div>
      {live.lines.length > 0 ? (
        <ul className="live-log">
          {live.lines.map((line, i) => (
            <li key={i} className={line.who}>
              <small>{line.who === 'netron' ? `Gemini Live · ${settings.live.geminiModel}` : t(lang, `live_${line.who}`)}</small>
              <span dir="auto">{line.text}</span>
            </li>
          ))}
        </ul>
      ) : null}
    </Panel>
  );
}
