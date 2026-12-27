/**
 * صفحة الإعدادات: التحكم بلوحات الشاشة الرئيسية، ثم لوحة الإعدادات التفصيلية
 * (الاسم، المظهر، اللغة، التنبيه، التكاملات، الخصوصية). الصوت والوكلاء والذاكرة في صفحاتها.
 */

import { messageOf } from '../core/messageOf';
import { t } from '../i18n';
import { SettingsView } from '../settings/Settings';
import { Panel } from '../ui/primitives';
import { COMMAND_PANELS } from './command/CommandCenter';
import type { ViewProps } from './context';

export function SettingsPage(props: ViewProps) {
  const { store, settings, lang, prefs, setPrefs } = props;
  const hidden = new Set(prefs.hiddenPanels);
  const flip = (id: string) => {
    const next = new Set(hidden);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setPrefs({ hiddenPanels: [...next] });
  };
  return (
    <div className="page">
      <div className="page-head"><h2>{t(lang, 'settingsTitle')}</h2></div>
      <div className="grid-2">
        <Panel title={t(lang, 'screenWidgets')}>
          <p className="muted small">{t(lang, 'screenWidgetsSub')}</p>
          <div className="switches cols">
            {COMMAND_PANELS.map((panel) => (
              <button key={panel.id} className={`switch ${hidden.has(panel.id) ? '' : 'on'}`} aria-pressed={!hidden.has(panel.id)} onClick={() => flip(panel.id)}><i />{t(lang, panel.key)}</button>
            ))}
          </div>
        </Panel>
        <Panel title={t(lang, 'coreVisual')}>
          <p className="muted small">{t(lang, 'coreVisualSub')}</p>
          <div className="seg wide">
            <button className={!prefs.useCharacter ? 'on' : ''} onClick={() => setPrefs({ useCharacter: false })}>{t(lang, 'sentinel')}</button>
            <button className={prefs.useCharacter ? 'on' : ''} disabled={!props.character.url} onClick={() => setPrefs({ useCharacter: true })}>{t(lang, 'character')}</button>
          </div>
          <div className="inline-form">
            <label className="btn ghost">
              {t(lang, 'loadGlb')}
              <input type="file" accept=".glb,.gltf,model/gltf-binary" hidden onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = '';
                if (file) props.character.save(file).then(() => setPrefs({ useCharacter: true })).catch((err) => store.setNote(messageOf(err)));
              }} />
            </label>
            {props.character.url ? <button className="btn ghost" onClick={() => { setPrefs({ useCharacter: false }); props.character.clear().catch((err) => store.setNote(messageOf(err))); }}>✕ {props.character.name}</button> : null}
          </div>
        </Panel>
      </div>
      <SettingsView settings={settings} lang={lang} keys={store.keys} onKeys={store.setKeys} onChange={store.persist} onNote={store.setNote} autostart={store.data?.autostart} onSynced={store.reload} />
    </div>
  );
}
