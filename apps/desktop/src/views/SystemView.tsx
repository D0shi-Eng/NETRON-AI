/**
 * مراقب النظام: مقاييس المعالج والذاكرة والشبكة مع رسوم زمنية حيّة.
 */

import { t } from '../i18n';
import { Panel, Ring, Sparkline } from '../ui/primitives';
import { healthScore } from './command/panels';
import type { ViewProps } from './context';

export function SystemView({ store, lang }: ViewProps) {
  const cpu = store.sample?.cpuPercent ?? 0;
  const mem = store.sample?.memPercent ?? 0;
  const rx = (store.sample?.netRxBytes ?? 0) / 1024;
  const tx = (store.sample?.netTxBytes ?? 0) / 1024;
  return (
    <div className="page">
      <div className="page-head"><h2>{t(lang, 'systemTitle')}</h2></div>
      <div className="grid-4">
        <Panel title={t(lang, 'health')}><Ring value={healthScore(cpu, mem)} size={150} label={t(lang, 'health')} /></Panel>
        <Panel title={t(lang, 'cpuUsage')}><Ring value={cpu} size={150} label="CPU" /></Panel>
        <Panel title={t(lang, 'memUsage')}><Ring value={mem} size={150} label="RAM" /></Panel>
        <Panel title={t(lang, 'netFlow')}>
          <ul className="stat-list"><li><span>↓ RX</span><b>{rx.toFixed(0)} KB/s</b></li><li><span>↑ TX</span><b>{tx.toFixed(0)} KB/s</b></li></ul>
        </Panel>
      </div>
      <div className="grid-3">
        <Panel title={`${t(lang, 'cpuUsage')} · 60s`}><Sparkline points={store.cpuHistory} max={100} height={120} /></Panel>
        <Panel title={`${t(lang, 'memUsage')} · 60s`}><Sparkline points={store.memHistory} max={100} height={120} /></Panel>
        <Panel title={`${t(lang, 'netFlow')} · 60s`}><Sparkline points={store.netHistory} height={120} /></Panel>
      </div>
    </div>
  );
}
