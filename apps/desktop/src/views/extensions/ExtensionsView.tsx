/**
 * صفحة الإضافات: كل إضافة بحالتها الحقيقية — مدمجة تعمل، بريد يُربط، خادم MCP منشور
 * لا يُعدّ عاملاً حتى ينجح ربطه، أو غير متاحة بعد (في قائمة مطوية أسفل الصفحة، بلا زر ربط ولا تُحسب).
 */
import { useEffect, useMemo, useState } from 'react';
import { t } from '../../i18n';
import { emailAccounts, emailRemove, emailTest, mcpList, mcpRefresh, mcpRemove, type EmailAccount, type McpServer } from '../../api';
import type { ViewId } from '../../core/types';
import type { ViewProps } from '../context';
import { Icon } from '../../ui/primitives';
import { messageOf } from '../../core/messageOf';
import { CATEGORIES, EXTENSIONS, catalogCounts, extDesc, extName, matchesQuery, type ExtCategory, type Extension } from './catalog';
import { EmailConnect } from './EmailConnect';
import { McpConnect } from './McpConnect';
import './extensions.css';

/** أين تعمل كل قدرة مدمجة. */
const READY_TARGET: Record<string, ViewId> = {
  models: 'models',
  voice: 'voice',
  memory: 'memory',
  project: 'workspaces',
  web: 'chat',
  desktop: 'agents',
};

const GMAIL = /@(gmail|googlemail)\.com$/i;

export function matchesAccount(ext: Extension, account: EmailAccount): boolean {
  if (ext.kind === 'microsoft') return account.kind === 'microsoft';
  if (ext.kind === 'gmail') return account.kind === 'imap' && GMAIL.test(account.address);
  return account.kind === 'imap' && !GMAIL.test(account.address);
}

const asList = <T,>(value: unknown): T[] => (Array.isArray(value) ? (value as T[]) : []);

export function ExtensionsView({ lang, go }: ViewProps) {
  const ar = lang === 'ar';
  const [category, setCategory] = useState<'all' | ExtCategory>('all');
  const [query, setQuery] = useState('');
  const [accounts, setAccounts] = useState<EmailAccount[]>([]);
  const [servers, setServers] = useState<McpServer[]>([]);
  const [mail, setMail] = useState<string | null>(null);
  const [mcp, setMcp] = useState<Extension | null | 'custom'>(null);
  const [note, setNote] = useState('');

  const reload = () => {
    // رد غير مصفوفة (نواة قديمة/محاكاة) لا يُسقط الصفحة
    emailAccounts().then((l) => setAccounts(asList(l))).catch(() => setAccounts([]));
    mcpList().then((l) => setServers(asList(l))).catch(() => setServers([]));
  };
  useEffect(reload, []);

  const [usable, planned] = useMemo(() => {
    const list = EXTENSIONS.filter((e) => (category === 'all' || e.category === category) && matchesQuery(e, query));
    return [list.filter((e) => e.status !== 'planned'), list.filter((e) => e.status === 'planned')];
  }, [category, query]);
  const connectedIds = useMemo(
    () => new Set([...servers.map((s) => s.id), ...EXTENSIONS.filter((e) => e.status === 'email' && accounts.some((a) => matchesAccount(e, a))).map((e) => e.id)]),
    [accounts, servers],
  );
  const counts = catalogCounts(EXTENSIONS, connectedIds);
  const custom = servers.filter((s) => !EXTENSIONS.some((e) => e.id === s.id));

  const say = (text: string) => setNote(text);
  const remove = async (job: () => Promise<unknown>) => {
    try {
      await job();
    } catch (err) {
      say(messageOf(err));
    }
    reload();
  };
  const testMail = async (account: EmailAccount) => {
    say(t(lang, 'extTesting'));
    try {
      const items = await emailTest(account.id);
      say(`${account.address}: ${items.length ? items.map((m) => m.subject || '—').join(' · ') : t(lang, 'extInboxEmpty')}`);
    } catch (err) {
      say(messageOf(err));
    }
  };
  const testServer = async (server: McpServer) => {
    say(t(lang, 'extTesting'));
    try {
      const count = await mcpRefresh(server.id);
      say(t(lang, 'extServerOk', { name: server.name, count: String(count) }));
      reload();
    } catch (err) {
      say(messageOf(err));
    }
  };

  const serverRow = (server: McpServer) => (
    <span key={server.id} className="ext-linked" dir="auto">
      ✓ {t(lang, 'extConnectedTools', { count: String(server.tools.length) })}
      <button type="button" className="link" onClick={() => void testServer(server)}>{t(lang, 'extTest')}</button>
      <button type="button" className="link" onClick={() => void remove(() => mcpRemove(server.id))}>{t(lang, 'extRemove')}</button>
    </span>
  );

  const card = (ext: Extension) => {
    const linked = ext.status === 'email' ? accounts.filter((a) => matchesAccount(ext, a)) : [];
    const server = servers.find((s) => s.id === ext.id);
    const name = extName(ext, lang);
    return (
      <div key={ext.id} className={`ext-card ${ext.status}`} data-ext={ext.id}>
        <div className="ext-icon" aria-hidden>{name.slice(0, 1)}</div>
        <div className="ext-body">
          <b dir="auto">{name}</b>
          <span dir="auto">{extDesc(ext, lang)}</span>
          {linked.map((a) => (
            <span key={a.id} className="ext-linked" dir="ltr">
              ✓ {a.address}
              <button type="button" className="link" onClick={() => void testMail(a)}>{t(lang, 'extTest')}</button>
              <button type="button" className="link" onClick={() => void remove(() => emailRemove(a.id))}>{t(lang, 'extRemove')}</button>
            </span>
          ))}
          {server ? serverRow(server) : null}
          {ext.status === 'ready' ? <span className="ext-kind">{t(lang, 'extBuiltInKind')}</span> : null}
          {ext.status === 'email' && !linked.length ? <span className="ext-kind">{t(lang, 'extEmailKind')}</span> : null}
          {ext.status === 'mcp' && !server ? (
            <span className="ext-kind"><span className="ext-verify">{t(lang, 'extVerify')}</span> · {t(lang, ext.kind === 'oauth' ? 'extKindOauth' : ext.kind === 'key' ? 'extKindKey' : 'extKindOpen')}</span>
          ) : null}
        </div>
        <div className="ext-action">
          {ext.status === 'ready' ? (
            <button type="button" className="ext-ready" aria-label={t(lang, 'extOpen', { name })} title={t(lang, 'extOpen', { name })} onClick={() => go(READY_TARGET[ext.kind] ?? 'chat')}><Icon name="chevron" size={14} /></button>
          ) : ext.status === 'email' ? (
            <button type="button" aria-label={t(lang, 'extConnectName', { name })} title={t(lang, 'extConnectName', { name })} onClick={() => setMail(ext.kind)}>+</button>
          ) : server ? (
            <span className="ext-ready-mark">✓</span>
          ) : (
            <button type="button" aria-label={t(lang, 'extVerifyName', { name })} title={t(lang, 'extVerify')} onClick={() => setMcp(ext)}>+</button>
          )}
        </div>
      </div>
    );
  };

  return (
    <div className="page ext-page">
      <div className="page-head">
        <h2>{t(lang, 'extTitle')}</h2>
        <p className="hint">
          {t(lang, 'extSummary', {
            available: String(counts.available),
            verify: String(counts.verify),
          })}
        </p>
      </div>
      <div className="ext-tabs" role="tablist">
        {CATEGORIES.map((c) => (
          <button key={c.id} type="button" role="tab" aria-selected={category === c.id} className={category === c.id ? 'on' : ''} onClick={() => setCategory(c.id)}>
            {ar ? c.ar : c.en}
          </button>
        ))}
      </div>
      <div className="ext-tools">
        <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(lang, 'extSearch')} aria-label={t(lang, 'extSearch')} />
        <button type="button" onClick={() => setMcp('custom')}>{t(lang, 'extCustomMcp')}</button>
      </div>
      <div role="status">{note ? <p className="ext-note" dir="auto">{note}</p> : null}</div>
      {custom.length ? (
        <div className="ext-grid">
          {custom.map((server) => (
            <div key={server.id} className="ext-card mcp" data-ext={server.id}>
              <div className="ext-icon" aria-hidden>{server.name.slice(0, 1)}</div>
              <div className="ext-body">
                <b dir="auto">{server.name}</b>
                <span dir="ltr">{server.url || [server.command, ...server.args].join(' ')}</span>
                {serverRow(server)}
              </div>
            </div>
          ))}
        </div>
      ) : null}
      {usable.length ? <div className="ext-grid">{usable.map(card)}</div> : <p className="muted">{t(lang, 'extNoMatch')}</p>}
      {planned.length ? (
        <details className="ext-planned">
          <summary>{t(lang, 'extPlannedTitle', { count: String(planned.length) })}</summary>
          <p className="hint">{t(lang, 'extPlannedSub')}</p>
          <ul>{planned.map((ext) => <li key={ext.id}><b dir="auto">{extName(ext, lang)}</b> <span dir="auto">{extDesc(ext, lang)}</span></li>)}</ul>
        </details>
      ) : null}
      {mail ? (
        <EmailConnect
          ar={ar}
          kind={mail}
          onLate={reload}
          onClose={() => setMail(null)}
          onDone={() => {
            setMail(null);
            reload();
            say(t(lang, 'extMailDone'));
          }}
        />
      ) : null}
      {mcp ? (
        <McpConnect
          ar={ar}
          ext={mcp === 'custom' ? null : mcp}
          onLate={reload}
          onClose={() => setMcp(null)}
          onDone={(server) => {
            setMcp(null);
            reload();
            say(t(lang, 'extMcpDone', { name: server.name, count: String(server.tools.length) }));
          }}
        />
      ) : null}
    </div>
  );
}
