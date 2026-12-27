/**
 * ربط حساب بريد حقيقي: Microsoft (Outlook.com/365) بتسجيل دخول رمز الجهاز،
 * أو IMAP بكلمة مرور تطبيق (Gmail وغيره). الحفظ لا يتم إلا بعد تسجيل دخول ناجح فعلاً.
 */
import { useEffect, useRef, useState } from 'react';
import { emailAddImap, emailMsFinish, emailMsStart, type DeviceCode } from '../../api';
import { messageOf } from '../../core/messageOf';
import { Dialog } from '../../ui/Dialog';

interface Props {
  ar: boolean;
  kind: string;
  onDone: () => void;
  onClose: () => void;
  /** اكتمل الربط بعد إغلاق النافذة: تُحدَّث القائمة فقط. */
  onLate: () => void;
}

export function EmailConnect({ ar, kind, onDone, onClose, onLate }: Props) {
  const microsoft = kind === 'microsoft';
  const [address, setAddress] = useState('');
  const [host, setHost] = useState('');
  const [password, setPassword] = useState('');
  const [clientId, setClientId] = useState('');
  const [code, setCode] = useState<DeviceCode | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const open = useRef(true);
  useEffect(() => { open.current = true; return () => { open.current = false; }; }, []);
  const finish = () => (open.current ? onDone() : onLate());
  const run = async (job: () => Promise<unknown>) => {
    setBusy(true);
    setError('');
    try {
      await job();
    } catch (err) {
      setError(messageOf(err));
      setCode(null);
    } finally {
      setBusy(false);
    }
  };

  const imap = () =>
    run(async () => {
      await emailAddImap(address, host, 993, password);
      setPassword('');
      finish();
    });

  const signIn = () =>
    run(async () => {
      const started = await emailMsStart(clientId);
      setCode(started);
      await emailMsFinish(clientId, started);
      setCode(null);
      finish();
    });

  return (
    <Dialog label={ar ? 'ربط البريد' : 'Connect mail'} onClose={onClose}>
      {microsoft ? (
        <>
          <h3>{ar ? 'ربط Outlook / Microsoft 365' : 'Connect Outlook / Microsoft 365'}</h3>
          <ol className="hint">
            <li>{ar ? 'افتح portal.azure.com ثم App registrations ثم New registration.' : 'Open portal.azure.com, then App registrations, then New registration.'}</li>
            <li>{ar ? 'اختر: Accounts in any organizational directory and personal Microsoft accounts.' : 'Choose: Accounts in any organizational directory and personal Microsoft accounts.'}</li>
            <li>{ar ? 'في Authentication فعّل Allow public client flows.' : 'In Authentication enable Allow public client flows.'}</li>
            <li>{ar ? 'انسخ Application (client) ID والصقه هنا. الصلاحية: قراءة البريد فقط (Mail.Read).' : 'Paste the Application (client) ID here. Permission: read mail only (Mail.Read).'}</li>
          </ol>
          <input value={clientId} onChange={(e) => setClientId(e.target.value)} placeholder="Application (client) ID" aria-label="Application (client) ID" dir="ltr" />
          {code ? (
            <p className="ext-code">
              {ar ? 'افتح ' : 'Open '}
              <b dir="ltr">{code.verificationUri}</b>
              {ar ? ' وأدخل الرمز: ' : ' and enter: '}
              <b dir="ltr">{code.userCode}</b>
              <br />
              {ar ? 'بانتظار موافقتك…' : 'Waiting for your approval…'}
            </p>
          ) : null}
          <button type="button" className="btn" disabled={busy || clientId.trim().length < 8} onClick={() => void signIn()}>
            {ar ? 'تسجيل الدخول بمايكروسوفت' : 'Sign in with Microsoft'}
          </button>
        </>
      ) : (
        <>
          <h3>{ar ? 'ربط بريد IMAP' : 'Connect IMAP mail'}</h3>
          <p className="hint">
            {kind === 'gmail'
              ? ar
                ? 'Gmail: فعّل التحقق بخطوتين ثم أنشئ كلمة مرور تطبيق من myaccount.google.com/apppasswords والصقها هنا (ليست كلمة مرورك العادية).'
                : 'Gmail: enable 2-step verification, create an app password at myaccount.google.com/apppasswords and paste it here (not your normal password).'
              : ar
                ? 'أدخل عنوانك وكلمة مرور تطبيق. اترك الخادم فارغاً للمزوّدين المعروفين.'
                : 'Enter your address and an app password. Leave the server empty for known providers.'}
          </p>
          <input value={address} onChange={(e) => setAddress(e.target.value)} placeholder="name@example.com" aria-label={ar ? 'العنوان' : 'Address'} dir="ltr" autoComplete="off" />
          {kind !== 'gmail' ? <input value={host} onChange={(e) => setHost(e.target.value)} placeholder={ar ? 'خادم IMAP (اختياري)' : 'IMAP server (optional)'} aria-label={ar ? 'خادم IMAP' : 'IMAP server'} dir="ltr" /> : null}
          <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder={ar ? 'كلمة مرور التطبيق' : 'App password'} aria-label={ar ? 'كلمة مرور التطبيق' : 'App password'} dir="ltr" autoComplete="new-password" />
          <button type="button" className="btn" disabled={busy || !address.includes('@') || !password} onClick={() => void imap()}>
            {busy ? (ar ? 'جارٍ التحقق…' : 'Checking…') : ar ? 'تحقق واربط' : 'Verify and connect'}
          </button>
        </>
      )}
      {error ? <p className="ext-error" dir="auto">{error}</p> : null}
      <button type="button" className="btn ghost" onClick={onClose}>
        {ar ? 'إغلاق' : 'Close'}
      </button>
    </Dialog>
  );
}
