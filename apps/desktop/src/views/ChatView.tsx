/**
 * صفحة المحادثة: قائمة المشاريع والمحادثات على الجانب، والمحادثة النشطة مع منتقي المشروع وحقل الإدخال.
 */

import { RichText } from '../ui/RichText';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { Icon, Panel } from '../ui/primitives';
import { ChatSidebar } from './chat/ChatSidebar';
import { ProjectPicker } from './chat/ProjectPicker';
import type { ViewProps } from './context';
import { useAttachments } from '../core/attachments';
import { AttachButton, AttachTray, MessageImages, ScreenButton } from '../ui/AttachBar';
import './chat/chat.css';

export function ChatView({ store, lang, name, send, voice, live }: ViewProps) {
  const [draft, setDraft] = useState('');
  const attachments = useAttachments(store.setNote);
  const log = useRef<HTMLDivElement>(null);
  // السجل وحده يُمرَّر: scrollIntoView كان يمرّر الصفحة كلها فيخفي العنوان ومنتقي المشروع
  useEffect(() => {
    log.current?.scrollTo({ top: log.current.scrollHeight, behavior: 'smooth' });
  }, [store.lines.length]);
  const time = (at: number) => new Date(at).toLocaleTimeString(lang === 'ar' ? 'ar-SA' : 'en-US', { hour: '2-digit', minute: '2-digit' });
  const project = store.workspaces.find((w) => w.id === store.chat.projectId);
  const title = store.sessions.find((s) => s.id === store.chat.activeId)?.title ?? t(lang, 'chatNewChat');
  const ready = Boolean(draft.trim()) || attachments.items.length > 0;
  const working = store.busy && store.busyIn === store.chat.activeId;
  const submit = () => {
    if (!ready || store.busy) return;
    send(draft, attachments.items);
    setDraft('');
    attachments.clear();
  };
  return (
    <div className="page chat-page">
      <ChatSidebar store={store} lang={lang} />
      <Panel className="chat-panel" title={title} aside={<ProjectPicker store={store} lang={lang} />}>
        {project ? (
          <p className="chat-where"><Icon name="folder" size={13} /> {t(lang, 'chatWorkingIn')} <code dir="ltr">{project.path}</code></p>
        ) : (
          <p className="chat-where muted">{t(lang, 'chatProjectHint')}</p>
        )}
        <div className="chat-log" ref={log}>
          {store.lines.length === 0 ? <p className="muted center">{t(lang, 'emptyTalk', { name })}</p> : null}
          {store.lines.map((line, i) =>
            line.role === 'tool' ? (
              <div key={i} className="msg-tool"><Icon name="bolt" size={12} /> <code dir="ltr">{line.text}</code></div>
            ) : line.role === 'info' ? (
              <p key={i} className="msg-info">{line.text}</p>
            ) : (
              <article key={i} className={`msg ${line.role}`}>
                <header><b>{line.role === 'user' ? t(lang, 'operator') : name.toUpperCase()}</b>{line.role === 'assistant' && line.model ? <em className="msg-model" dir="ltr">{line.model}</em> : null}{line.at ? <time>{time(line.at)}</time> : null}</header>
                <MessageImages images={line.images} />
                <div className="msg-body" dir="auto">{line.role === 'assistant' ? <RichText text={line.text} /> : line.text}</div>
              </article>
            ),
          )}
          {working ? <div className="typing"><i /><i /><i /></div> : null}
        </div>
        <AttachTray attachments={attachments} lang={lang} />
        <form
          className="command-input big"
          onPaste={attachments.onPaste}
          onSubmit={(event) => {
            event.preventDefault();
            submit();
          }}
        >
          <button type="button" className={`btn ghost ${voice.conversing ? 'live' : ''}`} onClick={voice.toggleConversation} title={t(lang, 'talkTo', { name })} aria-label={t(lang, 'talkTo', { name })} aria-pressed={voice.conversing}><Icon name="mic" /></button>
          <AttachButton attachments={attachments} lang={lang} />
          <ScreenButton live={live} lang={lang} />
          <textarea
            dir="auto"
            rows={1}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              // Enter يرسل، Shift+Enter سطر جديد
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                submit();
              }
            }}
            placeholder={t(lang, 'typeHere')}
            aria-label={t(lang, 'typeHere')}
          />
          {store.busy
            ? <button type="button" className="btn danger" onClick={store.stopTurn}><Icon name="stop" /> {t(lang, 'stopReply')}</button>
            : <button className="btn" disabled={!ready}><Icon name="send" /> {t(lang, 'send')}</button>}
        </form>
      </Panel>
    </div>
  );
}
