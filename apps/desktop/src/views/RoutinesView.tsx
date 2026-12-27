/**
 * الروتينات: أوامر مجدولة ينفذها نترون بنفسه في موعدها (يومي، أيام العمل، كل N دقيقة)،
 * مع «شغّل الآن» وإيقاف وحذف. الجدولة باللغة الطبيعية تمر عبر أداة routines لدى الوكيل.
 */

import { useState } from 'react';
import { t } from '../i18n';
import { Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';

type Kind = 'daily' | 'weekdays' | 'every';

/** يبني صيغة الموعد التي تفهمها النواة (desk::normalize_when). */
export function scheduleOf(kind: Kind, time: string, minutes: number): string {
  return kind === 'every' ? `every ${Math.max(1, Math.round(minutes))}m` : `${kind} ${time}`;
}

/** وصف مقروء للموعد. */
export function describeWhen(when: string, lang: 'ar' | 'en'): string {
  const [kind, value = ''] = when.split(' ');
  const n = value.replace('m', '');
  if (kind === 'every') return lang === 'ar' ? `كل ${n} دقيقة` : `every ${n} min`;
  if (kind === 'weekdays') return lang === 'ar' ? `أيام العمل ${value}` : `workdays ${value}`;
  if (kind === 'daily') return lang === 'ar' ? `يومياً ${value}` : `daily ${value}`;
  return when;
}

export function RoutinesView({ store, lang, name, send }: ViewProps) {
  const [title, setTitle] = useState('');
  const [kind, setKind] = useState<Kind>('daily');
  const [time, setTime] = useState('08:00');
  const [minutes, setMinutes] = useState(60);
  const [prompt, setPrompt] = useState('');
  const running = store.runningRoutines;
  const [confirm, setConfirm] = useState<string | null>(null);
  const active = store.routines.filter((r) => r.enabled).length;
  const create = async () => {
    if (!title.trim()) return;
    if (await store.createRoutine(title.trim(), scheduleOf(kind, time, minutes), kind === 'every' ? 'repeat' : kind)) setTitle('');
  };
  return (
    <div className="page">
      <div className="page-head row-between">
        <div>
          <h2>{t(lang, 'routinesTitle')}</h2>
          <p>{t(lang, 'routineHow')}</p>
        </div>
        <div className="active-model"><small>{t(lang, 'routinesActive')}</small><b>{active} / {store.routines.length}</b></div>
      </div>
      <div className="grid-2">
        <Panel title={t(lang, 'askToSchedule', { name })}>
          <form className="inline-form" onSubmit={(e) => { e.preventDefault(); if (!prompt.trim()) return; send(`${t(lang, 'askRoutine')}: ${prompt}`); setPrompt(''); }}>
            <input dir="auto" value={prompt} onChange={(e) => setPrompt(e.target.value)} placeholder={t(lang, 'routineExample')} aria-label={t(lang, 'askToSchedule', { name })} />
            <button className="btn" disabled={!prompt.trim()} aria-label={t(lang, 'send')} title={t(lang, 'send')}><Icon name="send" /></button>
          </form>
        </Panel>
        <Panel title={t(lang, 'routineNew')}>
          <form className="inline-form wrap" onSubmit={(e) => { e.preventDefault(); void create(); }}>
            <input dir="auto" value={title} onChange={(e) => setTitle(e.target.value)} placeholder={t(lang, 'routineTitle')} aria-label={t(lang, 'routineTitle')} style={{ flex: '1 1 100%' }} />
            <select value={kind} onChange={(e) => setKind(e.target.value as Kind)} aria-label={t(lang, 'routineWhen')}>
              <option value="daily">{t(lang, 'schedDaily')}</option>
              <option value="weekdays">{t(lang, 'schedWeekdays')}</option>
              <option value="every">{t(lang, 'schedEvery')}</option>
            </select>
            {kind === 'every' ? (
              <label className="inline-num"><input type="number" min={1} max={1440} value={minutes} onChange={(e) => setMinutes(Number(e.target.value))} dir="ltr" /> {t(lang, 'minutes')}</label>
            ) : (
              <input type="time" value={time} onChange={(e) => setTime(e.target.value)} dir="ltr" style={{ maxWidth: 130 }} aria-label={t(lang, 'routineWhen')} />
            )}
            <button className="btn" disabled={!title.trim() || (kind !== 'every' && !time)} aria-label={t(lang, 'routineNew')} title={t(lang, 'routineNew')}><Icon name="plus" /></button>
          </form>
        </Panel>
      </div>
      <Panel title={t(lang, 'navRoutines')} aside={<span className="tag">{store.routines.length}</span>}>
        {store.routines.length === 0 ? <p className="muted">{t(lang, 'noRoutines')}</p> : null}
        <ul className="routine-list">
          {store.routines.map((r) => (
            <li key={r.id} className={r.enabled ? 'on' : ''}>
              <span className="r-icon"><Icon name="bell" /></span>
              <div>
                <b dir="auto">{r.title}</b>
                <small>{describeWhen(r.when, lang)}{r.lastRun ? ` · ${t(lang, 'lastRun')} ${new Date(r.lastRun).toLocaleString(lang === 'ar' ? 'ar-SA' : 'en-GB', { dateStyle: 'short', timeStyle: 'short' })}` : ''}</small>
              </div>
              <button className="btn ghost" disabled={running.includes(r.id)} onClick={() => void store.runRoutine(r.id)}><Icon name="bolt" size={13} /> {running.includes(r.id) ? t(lang, 'routineRunning') : t(lang, 'routineRunNow')}</button>
              <button className={`switch ${r.enabled ? 'on' : ''}`} role="switch" aria-checked={r.enabled} onClick={() => void store.toggleRoutine(r.id, !r.enabled)} aria-label={t(lang, 'routineEnabled')}><i /></button>
              {confirm === r.id ? (
                <span className="tc-confirm">
                  <small>{t(lang, 'routineDeleteConfirm')}</small>
                  <button className="icon-btn danger" onClick={() => { setConfirm(null); void store.deleteRoutine(r.id); }} title={t(lang, 'taskDelete')}><Icon name="check" size={13} /></button>
                  <button className="icon-btn" onClick={() => setConfirm(null)} title={t(lang, 'cancel')}><Icon name="close" size={13} /></button>
                </span>
              ) : (
                <button className="link-btn" disabled={running.includes(r.id)} onClick={() => setConfirm(r.id)} title={t(lang, 'taskDelete')}><Icon name="trash" size={14} /></button>
              )}
            </li>
          ))}
        </ul>
      </Panel>
    </div>
  );
}
