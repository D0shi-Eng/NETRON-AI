/**
 * ربط إضافة عبر خادم MCP: تسجيل دخول بصفحة الخدمة (OAuth)، أو رمز وصول شخصي،
 * أو خادم مخصص (رابط https أو أمر محلي). لا يُحفظ شيء إلا بعد اتصال ناجح وقراءة الأدوات.
 */
import { useEffect, useRef, useState } from 'react';
import { mcpConnect, mcpConnectStdio, type McpServer } from '../../api';
import { messageOf } from '../../core/messageOf';
import { Dialog } from '../../ui/Dialog';
import { extName, type Extension } from './catalog';

interface Props {
  ar: boolean;
  /** null = خادم مخصص. */
  ext: Extension | null;
  onDone: (server: McpServer) => void;
  onClose: () => void;
  /** اكتمل الربط بعد إغلاق النافذة: تُحدَّث القائمة فقط ولا تُغلق نافذة أخرى فُتحت بعدها. */
  onLate: () => void;
}

/** يقسم سطر الأوامر مع احترام علامات الاقتباس. */
export function splitArgs(line: string): string[] {
  const out: string[] = [];
  const re = /"([^"]*)"|'([^']*)'|(\S+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(line))) out.push(m[1] ?? m[2] ?? m[3]);
  return out;
}

export function slug(text: string): string {
  return text.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || `custom-${Date.now()}`;
}

export function McpConnect({ ar, ext, onDone, onClose, onLate }: Props) {
  const custom = ext === null;
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [command, setCommand] = useState('');
  const [mode, setMode] = useState<'url' | 'command'>('url');
  const [key, setKey] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const open = useRef(true);
  useEffect(() => { open.current = true; return () => { open.current = false; }; }, []);
  const run = async (job: () => Promise<McpServer>) => {
    setBusy(true);
    setError('');
    try {
      const server = await job();
      if (open.current) onDone(server);
      else onLate();
    } catch (err) {
      setError(messageOf(err));
    } finally {
      setBusy(false);
    }
  };

  const connect = () =>
    run(() => {
      if (ext) return mcpConnect(ext.id, ext.name, ext.mcp ?? '', ext.kind === 'key' ? key : undefined);
      const label = name.trim() || (mode === 'url' ? url : command);
      if (mode === 'command') {
        const [cmd, ...args] = splitArgs(command);
        return mcpConnectStdio(slug(label), label, cmd ?? '', args);
      }
      return mcpConnect(slug(label), label, url.trim(), key || undefined);
    });

  const shown = ext ? extName(ext, ar ? 'ar' : 'en') : '';
  const ready = ext ? ext.kind !== 'key' || key.trim().length > 4 : mode === 'url' ? url.startsWith('http') : command.trim().length > 1;
  return (
    <Dialog label={ar ? 'ربط إضافة' : 'Connect extension'} onClose={onClose}>
      <h3 dir="auto">{ext ? (ar ? `ربط ${shown}` : `Connect ${shown}`) : ar ? 'خادم MCP مخصص' : 'Custom MCP server'}</h3>
      {ext ? <p className="hint" dir="ltr">{ext.mcp}</p> : null}
      {ext?.kind === 'oauth' ? (
        <p className="hint">
          {ar
            ? 'ستُفتح صفحة تسجيل الدخول الرسمية للخدمة في متصفحك. سجّل الدخول ووافق هناك، ثم عُد إلى نترون. لا يرى نترون كلمة مرورك.'
            : 'The service’s official sign-in page opens in your browser. Sign in and approve there, then come back. NETRON never sees your password.'}
        </p>
      ) : null}
      {ext?.kind === 'open' ? <p className="hint">{ar ? 'هذا الخادم عام ولا يحتاج تسجيل دخول.' : 'This server is public and needs no sign-in.'}</p> : null}
      {ext?.kind === 'key' || custom ? (
        <>
          {ext ? (
            <p className="hint">
              {ar
                ? 'هذه الخدمة لا تسمح بتسجيل الدخول التلقائي لتطبيقات جديدة. أنشئ رمز وصول شخصي (Personal access token / API key) من إعدادات المطوّر في حسابك والصقه هنا.'
                : 'This service does not allow automatic sign-in for new apps. Create a personal access token / API key in your account’s developer settings and paste it here.'}
            </p>
          ) : null}
          {custom ? (
            <>
              <div className="ext-tabs">
                <button type="button" className={mode === 'url' ? 'on' : ''} onClick={() => setMode('url')}>{ar ? 'رابط https' : 'https URL'}</button>
                <button type="button" className={mode === 'command' ? 'on' : ''} onClick={() => setMode('command')}>{ar ? 'أمر محلي' : 'Local command'}</button>
              </div>
              <input value={name} onChange={(e) => setName(e.target.value)} placeholder={ar ? 'الاسم' : 'Name'} aria-label={ar ? 'الاسم' : 'Name'} />
              {mode === 'url' ? (
                <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/mcp" aria-label="URL" dir="ltr" />
              ) : (
                <input value={command} onChange={(e) => setCommand(e.target.value)} placeholder={'npx -y @modelcontextprotocol/server-filesystem C:\\Docs'} aria-label={ar ? 'أمر محلي' : 'Local command'} dir="ltr" />
              )}
            </>
          ) : null}
          {mode === 'url' ? (
            <input type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder={ar ? (custom ? 'رمز الوصول (اختياري)' : 'رمز الوصول') : custom ? 'Access token (optional)' : 'Access token'} aria-label={ar ? 'رمز الوصول' : 'Access token'} dir="ltr" autoComplete="new-password" />
          ) : null}
        </>
      ) : null}
      <button type="button" className="btn" disabled={busy || !ready} onClick={() => void connect()}>
        {busy ? (ext?.kind === 'oauth' ? (ar ? 'بانتظار تسجيل دخولك في المتصفح…' : 'Waiting for your sign-in in the browser…') : ar ? 'جارٍ الاتصال…' : 'Connecting…') : ar ? 'اتصال' : 'Connect'}
      </button>
      {error ? <p className="ext-error" dir="auto">{error}</p> : null}
      <button type="button" className="btn ghost" onClick={onClose}>{ar ? 'إغلاق' : 'Close'}</button>
    </Dialog>
  );
}
