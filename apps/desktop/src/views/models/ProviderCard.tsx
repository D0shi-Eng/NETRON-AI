/**
 * بطاقة مزوّد موحّدة (محلي أو سحابي): الحالة، الوصف، مربع النموذج مع «معرّف آخر»،
 * وزر «استخدم». تصميم واحد لكل المزوّدين حتى تبقى الصفحة منظمة.
 */

import { useEffect, useState, type ReactNode } from 'react';
import type { ModelInfo } from '../../core/types';
import { t, type Lang } from '../../i18n';
import { Icon } from '../../ui/primitives';

export const OTHER = '__other__';

export interface ProviderCardProps {
  lang: Lang;
  name: string;
  badge: { text: string; ok: boolean };
  description: ReactNode;
  models: ModelInfo[];
  loading?: boolean;
  enabled: boolean;
  active: boolean;
  activeModel: string;
  onUse: (model: string) => void;
  onRefresh?: () => void;
  /** محتوى إضافي (مثل حقل المفتاح أو الرابط). */
  extra?: ReactNode;
  /** نتيجة فحص النموذج بعد «استخدم»: null = جارٍ. */
  check?: { ok: boolean | null; text: string };
}

export function ProviderCard(props: ProviderCardProps) {
  const { lang } = props;
  const [choice, setChoice] = useState('');
  const [custom, setCustom] = useState('');
  // اختيار ابتدائي: النموذج النشط إن كانت البطاقة نشطة، وإلا أول نموذج
  useEffect(() => {
    if (props.active && props.activeModel) {
      const known = props.models.some((m) => m.id === props.activeModel);
      setChoice(known ? props.activeModel : OTHER);
      if (!known) setCustom(props.activeModel);
    } else if (!choice || (choice !== OTHER && !props.models.some((m) => m.id === choice))) {
      setChoice(props.models[0]?.id ?? OTHER);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.active, props.activeModel, props.models]);
  const model = choice === OTHER ? custom.trim() : choice;
  return (
    <div className={`cli-card ${props.active ? 'active' : ''} ${props.enabled ? '' : 'off'}`}>
      <div className="cli-id">
        <b>{props.name}</b>
        <span className={`tag ${props.badge.ok ? 'ok' : ''}`}>{props.badge.text}</span>
      </div>
      <div className="cli-how">
        {props.description}
        {props.extra}
      </div>
      <div className="cli-pick">
        <label>
          {t(lang, 'model')} {props.models.length ? <em className="muted">({props.models.length})</em> : null}
          {props.onRefresh ? <button className="link-btn" onClick={props.onRefresh} title={t(lang, 'refreshModels')} aria-label={t(lang, 'refreshModels')}><Icon name="scan" size={12} /></button> : null}
        </label>
        <select value={choice} onChange={(e) => setChoice(e.target.value)} dir="ltr" disabled={props.loading}>
          {props.loading ? <option>{t(lang, 'scanning')}</option> : null}
          {props.models.map((m) => <option key={m.id} value={m.id}>{m.label || m.id}</option>)}
          <option value={OTHER}>{t(lang, 'otherId')}</option>
        </select>
        {choice === OTHER ? <input dir="ltr" value={custom} onChange={(e) => setCustom(e.target.value)} placeholder="model-id" aria-label={t(lang, 'otherId')} /> : null}
        {props.check ? (
          <small className={`probe ${props.check.ok === null ? '' : props.check.ok ? 'ok' : 'bad'}`} dir="auto" role="status">
            {props.check.ok === null ? t(lang, 'probing') : props.check.ok ? `${t(lang, 'probeOk')} · ${props.check.text}` : `${t(lang, 'probeFail')}: ${props.check.text}`}
          </small>
        ) : null}
      </div>
      <button className={`use-btn ${props.active ? 'on' : ''}`} disabled={!props.enabled || !model} onClick={() => props.onUse(model)}>
        {props.active ? <><Icon name="check" size={14} /> {t(lang, 'inUseF')}</> : t(lang, 'useModel')}
      </button>
    </div>
  );
}
