/**
 * بطاقات الموافقة فوق كل صفحة: المهمة متوقفة حتى يجيب المستخدم، فلا ترتبط بصفحة أو لوحة يمكن إخفاؤها.
 * النص الكامل يُعرض قابلاً للتمرير قبل الزر: لا موافقة على ما لم يُرَ.
 */

import type { NetronStore } from '../core/useNetron';
import { t, type Lang } from '../i18n';
import { Icon } from './primitives';

export function ApprovalCards({ store, lang }: { store: NetronStore; lang: Lang }) {
  const [current, ...rest] = store.approvals;
  if (!current) return null;
  const from = current.sessionId ? store.sessions.find((s) => s.id === current.sessionId)?.title : undefined;
  const risk = t(lang, `risk_${current.risk}`);
  const full = current.detail || current.summary;
  return (
    <section className={`approval risk-${current.risk}`} role="alertdialog" aria-label={t(lang, 'needsYou')} aria-describedby="approval-detail">
      <header>
        <Icon name="shield" />
        <b>{t(lang, current.id === 'blocked' ? 'approvalBlocked' : 'approvalTitle')}</b>
        {current.tool ? <code dir="ltr">{current.tool}</code> : null}
        <span className="tag warn">{risk === `risk_${current.risk}` ? current.risk : risk}</span>
        {rest.length ? <span className="tag">{t(lang, 'approvalMore', { count: String(rest.length) })}</span> : null}
      </header>
      {from ? <small dir="auto">{from}</small> : null}
      <pre id="approval-detail" dir="auto" tabIndex={0}>{full}</pre>
      <footer>
        {current.id === 'blocked' ? (
          <button className="btn ghost" onClick={() => store.decide(current.id, false)}>{t(lang, 'dismiss')}</button>
        ) : (
          <>
            <button className="btn ghost" onClick={() => store.decide(current.id, false)}>{t(lang, 'deny')}</button>
            <button className="btn" onClick={() => store.decide(current.id, true)}>{t(lang, 'approve')}</button>
          </>
        )}
      </footer>
    </section>
  );
}
