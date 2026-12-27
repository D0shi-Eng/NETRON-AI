/**
 * صفحة المزوّدين والنماذج، مقسمة إلى تبويبات منظمة:
 * نظرة عامة، الخوادم المحلية، واجهات السحابة، أدوات سطر الأوامر.
 * كل مزوّد بطاقة مستقلة بنفس التصميم (ProviderCard) مع مربع اختيار النموذج وزر «استخدم».
 */

import { useCallback, useEffect, useState } from 'react';
import { deleteKey, probeModel, providerAccount, providerModels, saveKey } from '../api';
import { messageOf } from '../core/messageOf';
import type { ModelInfo } from '../core/types';
import { t } from '../i18n';
import { PROVIDER_CATALOG, chooseModel, providerName, type NetronSettings } from '../shared';
import { DraftField } from '../ui/DraftField';
import { Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';
import { ProviderCard } from './models/ProviderCard';

type Tab = 'overview' | 'local' | 'cloud' | 'cli';
type Provider = (typeof PROVIDER_CATALOG)[number];
type UrlField = 'ollamaUrl' | 'lmStudioUrl' | 'llamaUrl' | 'nousBaseUrl' | 'compatibleBaseUrl';

/** حقل الرابط القابل للتعديل لكل مزوّد يحتاجه. */
const URL_FIELD: Record<string, UrlField> = {
  ollama: 'ollamaUrl', lmstudio: 'lmStudioUrl', llamacpp: 'llamaUrl', nous: 'nousBaseUrl', compatible: 'compatibleBaseUrl',
};

/** مكان الحصول على المفتاح لكل شركة. */
const KEY_URL: Record<string, string> = {
  anthropic: 'console.anthropic.com', openai: 'platform.openai.com/api-keys', gemini: 'aistudio.google.com/apikey',
  deepseek: 'platform.deepseek.com', xai: 'console.x.ai', groq: 'console.groq.com/keys', openrouter: 'openrouter.ai/keys',
  nous: 'portal.nousresearch.com', compatible: '',
};

const CLI_HOWTO: Record<string, { en: string; ar: string; login: string }> = {
  'cli-claude': { en: 'Uses your Claude subscription through claude -p.', ar: 'يستخدم اشتراك Claude عبر claude -p.', login: 'claude auth login' },
  'cli-codex': { en: 'ChatGPT session through codex exec. Models are read from Codex’s own cache.', ar: 'جلسة ChatGPT عبر codex exec. النماذج تُقرأ من ذاكرة Codex نفسه.', login: 'codex login' },
  'cli-gemini': { en: 'Google account through gemini -p.', ar: 'حساب Google عبر gemini -p.', login: 'gemini' },
  'cli-hermes': { en: 'Hermes Agent one-shot mode with its configured provider.', ar: 'وضع الطلقة الواحدة في Hermes Agent بمزوّده المضبوط.', login: 'hermes setup' },
};

export function ModelsView({ store, settings, lang }: ViewProps) {
  const [tab, setTab] = useState<Tab>('overview');
  const [models, setModels] = useState<Record<string, ModelInfo[]>>({});
  const [loading, setLoading] = useState<Record<string, boolean>>({});
  const [keyDraft, setKeyDraft] = useState<Record<string, string>>({});
  const [account, setAccount] = useState<Record<string, string>>({});
  const active = settings.providers.active;
  const name = (p: Provider) => providerName(p, lang);

  const load = useCallback(async (id: string) => {
    setLoading((prev) => ({ ...prev, [id]: true }));
    const list = await providerModels(id).catch(() => [] as ModelInfo[]);
    // «reflex» بديل بلا نموذج يعيده من لم يرد خادمه: ليس نموذجاً يُختار
    setModels((prev) => ({ ...prev, [id]: list.filter((m) => m.id !== 'reflex') }));
    setLoading((prev) => ({ ...prev, [id]: false }));
  }, []);

  // تحميل نماذج كل مزوّد قابل للاستخدام عند فتح الصفحة
  useEffect(() => {
    for (const p of PROVIDER_CATALOG) {
      const usable = p.kind === 'local' || p.kind === 'cli' || (p.kind === 'cloud' && store.keys.includes(p.key));
      if (usable && p.id !== 'reflex') void load(p.id);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load, store.keys.join(',')]);

  // بعد الاختيار يُفحص النموذج فعلاً: كان نموذج لا يقبل الحوار يُختار بصمت فتفشل كل رسالة
  const [checks, setChecks] = useState<Record<string, { ok: boolean | null; text: string }>>({});
  const use = (providerId: string, model: string) => {
    store.persist(chooseModel(settings, providerId, model));
    setChecks((c) => ({ ...c, [providerId]: { ok: null, text: '' } }));
    store.flushSettings()
      .then(() => probeModel(providerId, model))
      .then((r) => setChecks((c) => ({ ...c, [providerId]: { ok: r.ok, text: r.ok ? `${r.ms ?? 0} ms` : r.text } })))
      .catch((e) => setChecks((c) => ({ ...c, [providerId]: { ok: false, text: messageOf(e) } })));
  };
  // قائمة فارغة من خادم محلي = غير متصل
  const liveModels = (id: string) => models[id] ?? [];
  // يُحفظ أولاً ثم تُقرأ النماذج من العنوان الجديد (كانت تُقرأ من القديم قبل انتهاء مهلة الحفظ)
  const setUrl = (field: UrlField, value: string, id: string) => {
    if (value && !/^https?:\/\//i.test(value)) return t(lang, 'badUrl');
    store.persist({ ...settings, providers: { ...settings.providers, [field]: value } as NetronSettings['providers'] });
    void store.flushSettings().then(() => load(id));
  };

  const cliStatus = (p: Provider) => store.clis.find((c) => c.name === ('cli' in p ? p.cli : ''));
  const ready = (p: Provider) =>
    p.kind === 'local' ? liveModels(p.id).length > 0
      : p.kind === 'cli' ? Boolean(cliStatus(p)?.installed)
        : p.kind === 'cloud' ? store.keys.includes(p.key) : false;

  const card = (p: Provider) => {
    const urlField = URL_FIELD[p.id];
    const isActive = active.providerId === p.id;
    if (p.kind === 'local') {
      const online = liveModels(p.id).length > 0;
      return (
        <ProviderCard
          key={p.id} lang={lang} name={name(p)} active={isActive} activeModel={active.model}
          badge={{ text: online ? t(lang, 'online') : t(lang, 'offline'), ok: online }}
          description={<span>{t(lang, online ? 'localOnline' : 'localOffline')}</span>}
          extra={urlField ? <DraftField className="url-input" value={settings.providers[urlField]} ariaLabel={t(lang, 'serverAddress')} onCommit={(v) => setUrl(urlField, v, p.id)} /> : null}
          models={liveModels(p.id)} loading={loading[p.id]} enabled={online} check={checks[p.id]}
          onUse={(m) => use(p.id, m)} onRefresh={() => void load(p.id)}
        />
      );
    }
    if (p.kind === 'cli') {
      const cli = cliStatus(p);
      const howto = CLI_HOWTO[p.id];
      return (
        <ProviderCard
          key={p.id} lang={lang} name={name(p)} active={isActive} activeModel={active.model}
          badge={{ text: cli?.installed ? t(lang, 'installed') : t(lang, 'missing'), ok: Boolean(cli?.installed) }}
          description={<span>{lang === 'ar' ? howto.ar : howto.en} {t(lang, 'loginCmd')}: <code dir="ltr">{howto.login}</code>{cli?.installed ? <small className="ver" dir="ltr">{cli.detail}</small> : null}</span>}
          models={models[p.id] ?? []} loading={loading[p.id]} enabled={Boolean(cli?.installed)} check={checks[p.id]}
          onUse={(m) => use(p.id, m)}
        />
      );
    }
    const hasKey = store.keys.includes(p.key);
    return (
      <ProviderCard
        key={p.id} lang={lang} name={name(p)} active={isActive} activeModel={active.model}
        badge={{ text: hasKey ? t(lang, 'keySaved') : t(lang, 'noKey'), ok: hasKey }}
        description={
          <span>
            {KEY_URL[p.id] ? <>{t(lang, 'getKeyAt')} <code dir="ltr">{KEY_URL[p.id]}</code></> : t(lang, 'compatibleHint')}
            {account[p.id] ? <small className="ver">{account[p.id]}</small> : null}
          </span>
        }
        extra={
          <div className="key-row">
            {urlField ? <DraftField className="url-input" placeholder="https://…/v1" value={settings.providers[urlField]} ariaLabel={t(lang, 'serverAddress')} onCommit={(v) => setUrl(urlField, v, p.id)} /> : null}
            <form
              className="inline-form"
              onSubmit={async (event) => {
                event.preventDefault();
                const value = keyDraft[p.key]?.trim();
                if (!value) return;
                try {
                  await saveKey(p.key, value);
                  store.setKeys([...new Set([...store.keys, p.key])]);
                  setKeyDraft({ ...keyDraft, [p.key]: '' });
                  await load(p.id);
                } catch (err) {
                  store.setNote(messageOf(err));
                }
              }}
            >
              <input type="password" autoComplete="off" dir="ltr" value={keyDraft[p.key] || ''} placeholder={t(lang, hasKey ? 'keyReplace' : 'keyPaste')} aria-label={`${name(p)} · ${t(lang, 'keyPaste')}`} onChange={(e) => setKeyDraft({ ...keyDraft, [p.key]: e.target.value })} />
              <button className="btn">{t(lang, 'save')}</button>
              {hasKey ? (
                <>
                  <button type="button" className="btn ghost" title={t(lang, 'account')} aria-label={t(lang, 'account')} onClick={async () => {
                    const info = await providerAccount(p.id).catch(() => null);
                    setAccount({ ...account, [p.id]: info ? [info.summary, info.limitation].filter(Boolean).join(' · ') : '—' });
                  }}><Icon name="shield" /></button>
                  <button type="button" className="btn ghost" title={t(lang, 'keyDelete')} aria-label={t(lang, 'keyDelete')} onClick={async () => {
                    try {
                      await deleteKey(p.key);
                      store.setKeys(store.keys.filter((k) => k !== p.key));
                      setModels((prev) => ({ ...prev, [p.id]: [] }));
                    } catch (err) {
                      store.setNote(messageOf(err));
                    }
                  }}><Icon name="close" /></button>
                </>
              ) : null}
            </form>
          </div>
        }
        models={models[p.id] ?? []} loading={loading[p.id]} enabled={hasKey}
        check={checks[p.id]} onUse={(m) => use(p.id, m)} onRefresh={hasKey ? () => void load(p.id) : undefined}
      />
    );
  };

  const groups: { id: Tab; key: string; icon: string; list: Provider[] }[] = [
    { id: 'local', key: 'localServers', icon: 'cpu', list: PROVIDER_CATALOG.filter((p) => p.kind === 'local') },
    { id: 'cloud', key: 'cloudApis', icon: 'globe', list: PROVIDER_CATALOG.filter((p) => p.kind === 'cloud') },
    { id: 'cli', key: 'cliTitle', icon: 'terminal', list: PROVIDER_CATALOG.filter((p) => p.kind === 'cli') },
  ];
  const activeProvider = PROVIDER_CATALOG.find((p) => p.id === active.providerId);
  const activeReady = activeProvider ? ready(activeProvider) : false;

  return (
    <div className="page providers-page">
      <div className="page-head row-between">
        <div>
          <h2>{t(lang, 'modelsTitle')}</h2>
          <p>{t(lang, 'modelsSub')}</p>
        </div>
        <div className={`active-model ${activeReady ? '' : 'warn'}`}>
          <small>{t(lang, 'activeModel')}</small>
          <b dir="ltr">{active.model || t(lang, active.providerId ? 'defaultModel' : 'noModel')}</b>
          <em>{activeProvider ? name(activeProvider) : 'auto'}{activeReady ? '' : ` · ${t(lang, 'notReady')}`}</em>
        </div>
      </div>

      <nav className="sub-tabs">
        <button className={tab === 'overview' ? 'on' : ''} onClick={() => setTab('overview')}><Icon name="grid" /> {t(lang, 'overview')}</button>
        {groups.map((g) => (
          <button key={g.id} className={tab === g.id ? 'on' : ''} onClick={() => setTab(g.id)}>
            <Icon name={g.icon} /> {t(lang, g.key)} <em>{g.list.filter(ready).length}/{g.list.length}</em>
          </button>
        ))}
      </nav>

      {tab === 'overview' ? (
        <div className="grid-3">
          {groups.map((g) => (
            <Panel key={g.id} title={t(lang, g.key)} aside={<button className="link-btn" onClick={() => setTab(g.id)}>{t(lang, 'viewAll')} ›</button>}>
              <ul className="prov-list">
                {g.list.map((p) => (
                  <li key={p.id} className={active.providerId === p.id ? 'active' : ''}>
                    <span className="prov-badge">{p.nameEn.slice(0, 1)}</span>
                    <span className="prov-name"><b>{name(p)}</b><small>{ready(p) ? `${models[p.id]?.length ?? 0} ${t(lang, 'models')}` : t(lang, 'notLinked')}</small></span>
                    <i className={`dot ${ready(p) ? 'on' : 'off'}`} />
                  </li>
                ))}
              </ul>
            </Panel>
          ))}
        </div>
      ) : (
        <section className="cli-subs panel">
          <i className="corner tr" /><i className="corner bl" />
          <small className="cli-kicker">{t(lang, tab === 'cli' ? 'subSessions' : tab === 'local' ? 'onThisPc' : 'byApiKey')}</small>
          <h3>{t(lang, groups.find((g) => g.id === tab)!.key)}</h3>
          <p className="muted">{t(lang, tab === 'cli' ? 'cliSub' : tab === 'local' ? 'localSub' : 'cloudSub')}</p>
          <div className="cli-cards">{groups.find((g) => g.id === tab)!.list.map(card)}</div>
        </section>
      )}
    </div>
  );
}
