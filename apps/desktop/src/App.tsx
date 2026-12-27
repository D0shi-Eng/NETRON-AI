/**
 * جذر التطبيق: يركّب المخزن وطبقة الصوت والقشرة والصفحات فقط.
 * لا منطق مجال هنا؛ كل مسؤولية في وحدتها.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { usePrefs } from './core/prefs';
import { useCharacter } from './core/character';
import type { OutgoingImage, ViewId } from './core/types';
import { useNetron } from './core/useNetron';
import { useVoice } from './core/useVoice';
import { useFolderDrop } from './core/useFolderDrop';
import { useVisible } from './core/visibility';
import { ATTACH_EVENT, isImagePath } from './core/attachments';
import { useLive } from './core/useLive';
import { t, type Lang } from './i18n';
import { resolveTheme } from './shared';
import { BottomDock } from './shell/BottomDock';
import { Icon } from './ui/primitives';
import { ErrorBoundary } from './ui/ErrorBoundary';
import { NAV, TopBar } from './shell/TopBar';
import { Backdrop, Intro } from './shell/Backdrop';
import { ApprovalCards } from './ui/ApprovalCards';
import { AgentsView } from './views/AgentsView';
import { ChatView } from './views/ChatView';
import { CommandCenter } from './views/command/CommandCenter';
import type { ViewProps } from './views/context';
import { MemoryView } from './views/MemoryView';
import { ModelsView } from './views/ModelsView';
import { SettingsPage } from './views/SettingsPage';
import { SystemView } from './views/SystemView';
import { TasksView } from './views/tasks/TasksView';
import { VoiceView } from './views/VoiceView';
import { ActivityView } from './views/ActivityView';
import { RoutinesView } from './views/RoutinesView';
import { WorkspacesView } from './views/WorkspacesView';
import { ExtensionsView } from './views/extensions/ExtensionsView';

const VIEWS: Record<ViewId, (props: ViewProps) => React.JSX.Element> = {
  command: CommandCenter,
  chat: ChatView,
  tasks: TasksView,
  routines: RoutinesView,
  workspaces: WorkspacesView,
  activity: ActivityView,
  agents: AgentsView,
  models: ModelsView,
  memory: MemoryView,
  voice: VoiceView,
  system: SystemView,
  extensions: ExtensionsView,
  settings: SettingsPage,
};

export function App() {
  const store = useNetron();
  const [prefs, setPrefs] = usePrefs();
  const character = useCharacter();
  const [view, setView] = useState<ViewId>('command');
  const [booted, setBooted] = useState(false);
  const { settings } = store;
  const lang: Lang = settings?.general.language || 'en';
  const name = settings?.general.assistantName || 'NETRON';

  // الإرسال يمر عبر مرجع حتى تستطيع طبقة الصوت استدعاءه قبل تعريفه
  const sendRef = useRef<(message: string) => Promise<void>>(async () => undefined);
  const voiceSendRef = useRef<(message: string) => Promise<void>>(async () => undefined);
  const live = useLive(store.setNote, lang, () => store.chat.activeId);
  const visible = useVisible();
  const voice = useVoice({ settings, paused: live.running || live.starting, busy: store.busy, setMode: store.setMode, setNote: store.setNote, ask: (message) => voiceSendRef.current(message), stopLive: live.stop, startLive: live.start });
  const send = useCallback(
    async (message: string, images: OutgoingImage[] = []) => {
      // أثناء المحادثة الحية الصور تذهب لـ Gemini Live (يراها ويتكلم عنها) بدل نموذج المحادثة
      if (images.length && live.running) {
        const sent: string[] = [];
        for (const image of images) if (await live.shareImage({ mime: image.mime, data: image.data }, sent.length ? '' : message)) sent.push(image.preview);
        // ما لم يصل للجلسة لا يظهر كأنه أُرسل (سببه في الملاحظة)
        if (sent.length) store.pushLine({ role: 'user', text: message.trim() || '🖼', at: Date.now(), images: sent });
        return;
      }
      await store.ask(message, prefs.speakReplies ? voice.say : undefined, false, images);
    },
    [live, prefs.speakReplies, store, voice.say],
  );
  sendRef.current = send;
  // ما يُقال بالصوت: ينفذه عقل نترون المختار في صفحة الصوت، ويُنطق بمحرك الصوت المختار
  voiceSendRef.current = (message: string) => store.ask(message, voice.say, true);

  // إفلات مجلد أو صور في أي مكان: يُرفق مشروعاً وتُفتح صفحة المحادثة عليه
  const { addProject } = store.chat;
  const { setNote } = store;
  const onDrop = useCallback((paths: string[]) => {
    // صور مُفلتة: تُرفق بحقل الإدخال الظاهر بدل اعتبارها مجلد مشروع
    const images = paths.filter(isImagePath);
    if (images.length) {
      const taken = images.map((detail) => !window.dispatchEvent(new CustomEvent(ATTACH_EVENT, { detail, cancelable: true })));
      if (!taken.some(Boolean)) setNote(t(lang, 'dropNoComposer'));
      return;
    }
    void addProject(paths[0]).then((id) => { if (id) setView('chat'); });
  }, [addProject, lang, setNote]);
  const dropping = useFolderDrop(onDrop);

  // اختصار محفوظ لم يُسجَّل (محجوز لبرنامج آخر): يُقال مرة عند التشغيل بدل أن يبدو معطلاً
  const hotkeyError = store.data?.hotkeyError;
  useEffect(() => { if (hotkeyError) setNote(hotkeyError); }, [hotkeyError, setNote]);

  // إخفاء الملاحظة تلقائياً بعد 8 ثوانٍ
  useEffect(() => {
    if (!store.note) return;
    const id = window.setTimeout(() => store.setNote(''), 8000);
    return () => window.clearTimeout(id);
  }, [store.note, store.setNote]);

  // تطبيق السمة واتجاه الكتابة حسب اللغة
  useEffect(() => {
    const root = document.documentElement;
    root.lang = lang;
    root.dir = lang === 'ar' ? 'rtl' : 'ltr';
    document.title = name;
    if (!settings) return;
    const theme = resolveTheme(settings);
    root.dataset.theme = settings.appearance.theme;
    root.dataset.motion = settings.appearance.reducedMotion ? 'reduced' : 'full';
    root.style.setProperty('--accent', theme.accent);
    root.style.setProperty('--accent-2', theme.accent2);
    root.style.setProperty('--bg', theme.bg);
  }, [lang, name, settings]);

  // اختصارات لوحة المفاتيح: Ctrl+, للإعدادات، Ctrl+1..9 للصفحات بترتيب الشريط، Esc للعودة
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // Esc داخل حقل أو نافذة حوار يخصه وحده: كان يغادر الصفحة ويضيع النص المكتوب
      const inField = event.target instanceof HTMLElement && event.target.closest('input, textarea, select, dialog');
      if (event.key === 'Escape' && !event.defaultPrevented && !inField && !document.querySelector('dialog[open]')) setView('command');
      if ((event.ctrlKey || event.metaKey) && event.key === ',') {
        event.preventDefault();
        setView('settings');
      }
      const index = Number(event.key) - 1;
      if ((event.ctrlKey || event.metaKey) && index >= 0 && index < NAV.length) {
        event.preventDefault();
        setView(NAV[index].id);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  if (!settings) {
    return (
      <div className="shell">
        <Backdrop />
        <div className="boot-screen">
          <div className="boot-core" />
          <p>{store.error ? `${t(lang, 'offlineApi')} — ${store.error}` : t(lang, 'loading')}</p>
          {store.error ? <button className="btn" onClick={() => void store.reload()}>{t(lang, 'retry')}</button> : null}
        </div>
      </div>
    );
  }

  const props: ViewProps = { store, settings, voice, lang, name, go: setView, send: (m, images) => void send(m, images), prefs, setPrefs, character, live, visible };
  const Current = VIEWS[view];
  return (
    <div className={`shell view-${view}`}>
      <Backdrop scanlines={settings.appearance.scanlines} />
      {!booted && !settings.appearance.reducedMotion ? <Intro name={name} onDone={() => setBooted(true)} /> : null}
      <TopBar
        lang={lang}
        name={name}
        userName={settings.general.userName}
        mode={store.mode}
        healthy={!store.error}
        view={view}
        notices={store.notices.length}
        onView={setView}
        onLang={() => store.persist({ ...settings, general: { ...settings.general, language: lang === 'ar' ? 'en' : 'ar' } })}
      />
      <main className="main" key={view}>
        <ErrorBoundary resetKey={view} title={t(lang, 'viewCrashed')} retry={t(lang, 'retry')}>
          <Current {...props} />
        </ErrorBoundary>
      </main>
      {dropping ? <div className="drop-hint"><Icon name="folder" size={28} /> {t(lang, 'chatDrop')}</div> : null}
      <ApprovalCards store={store} lang={lang} />
      <div role="status">{store.note ? <button className="toast" onClick={() => store.setNote('')} title={t(lang, 'dismiss')}><Icon name="bell" size={14} /> <span dir="auto">{store.note}</span></button> : null}</div>
      <BottomDock {...props} />
    </div>
  );
}
