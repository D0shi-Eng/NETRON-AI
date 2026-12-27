/**
 * «عقل نترون»: النموذج الذي ينفذ المهام. مستقل عن صوت الرد (Gemini/OpenAI/ElevenLabs/Edge)
 * وعن نموذج المحادثة النصية. كل ما تطلبه بصوتك يُنفَّذ بهذا العقل، والصوت يعلن النتيجة.
 */
import { PROVIDER_CATALOG, TASK_BRAINS, type NetronSettings, type TaskBrain } from '../../shared';
import type { Lang } from '../../i18n';
import { DraftField } from '../../ui/DraftField';
import { Panel } from '../../ui/primitives';

const LABELS: Record<TaskBrain, { ar: string; en: string; hint: { ar: string; en: string } }> = {
  none: { ar: 'غير مضبوط', en: 'Not set', hint: { ar: 'Gemini Live يحاور فقط ولا ينفذ مهام. بقية الأصوات تنفذ بنموذج المحادثة.', en: 'Gemini Live only talks and runs no tasks. Every other voice uses the chat model.' } },
  'codex-cli': { ar: 'Codex (سطر الأوامر)', en: 'Codex CLI', hint: { ar: 'بحساب ChatGPT المسجّل في Codex.', en: 'Uses your ChatGPT sign-in in Codex.' } },
  'claude-cli': { ar: 'Claude Code (سطر الأوامر)', en: 'Claude Code CLI', hint: { ar: 'بحساب Claude المسجّل؛ يحتاج رصيداً متاحاً.', en: 'Uses your Claude sign-in; needs available usage.' } },
  hermes: { ar: 'Hermes Agent', en: 'Hermes Agent', hint: { ar: 'وكيل Hermes المثبت محلياً.', en: 'The locally installed Hermes agent.' } },
  provider: { ar: 'نموذج المحادثة الحالي', en: 'Current chat model', hint: { ar: 'نفس المزوّد والنموذج المختارين في صفحة النماذج.', en: 'The provider and model chosen on the Models page.' } },
  route: { ar: 'مزوّد ونموذج أختارهما', en: 'A provider and model I choose', hint: { ar: 'أي مزوّد بمفتاحه من صفحة النماذج (منفصل عن مفتاح الصوت).', en: 'Any provider with its key from the Models page (separate from the voice key).' } },
};

/** وصف العقل الفعلي الذي سينفذ (يُعرض للمستخدم). */
export function brainSummary(settings: NetronSettings): string {
  const live = settings.live;
  const active = settings.providers.active;
  switch (live.taskBrain) {
    case 'codex-cli': return `cli-codex · ${active.providerId === 'cli-codex' && active.model ? active.model : 'default'}`;
    case 'claude-cli': return `cli-claude · ${active.providerId === 'cli-claude' && active.model ? active.model : 'default'}`;
    case 'hermes': return 'cli-hermes · default';
    case 'provider': return `${active.providerId || '—'} · ${active.model || '—'}`;
    case 'route': return live.taskRoute.providerId ? `${live.taskRoute.providerId} · ${live.taskRoute.model || 'default'}` : '—';
    default: return '—';
  }
}

export function BrainPanel({ lang, settings, keys, onSave }: { lang: Lang; settings: NetronSettings; keys: string[]; onSave: (next: NetronSettings) => void }) {
  const ar = lang === 'ar';
  const live = settings.live;
  const set = (part: Partial<NetronSettings['live']>) => onSave({ ...settings, live: { ...live, ...part } });
  const missingKey = live.taskBrain === 'route' && live.taskRoute.providerId && !live.taskRoute.providerId.startsWith('cli-') && !['ollama', 'lmstudio', 'llamacpp'].includes(live.taskRoute.providerId) && !keys.includes(live.taskRoute.providerId);
  return (
    <Panel title={ar ? 'عقل NETRON · من ينفذ المهام' : 'NETRON brain · who carries out tasks'} className="brain-panel" aside={<span className={`tag ${live.taskBrain === 'none' ? 'warn' : 'ok'}`} dir="ltr">{brainSummary(settings)}</span>}>
      <p className="muted small">
        {ar
          ? 'الصوت (أي محرك تختاره بالأسفل) هو الوسيط بينك وبين هذا العقل: كل ما تطلبه بصوتك ينفذه هذا العقل، ثم يُعلن الصوت النتيجة. المحادثة النصية تستخدم نموذج صفحة النماذج.'
          : 'The voice (whichever engine you pick below) is the go-between: everything you ask by voice is done by this brain, then the voice reports the result. Typed chat uses the Models page model.'}
      </p>
      <div className="brain-options">
        {TASK_BRAINS.map((b) => (
          <button key={b} type="button" data-brain={b} className={`engine ${live.taskBrain === b ? 'on' : ''}`} aria-pressed={live.taskBrain === b} onClick={() => set({ taskBrain: b })}>
            <b>{ar ? LABELS[b].ar : LABELS[b].en}</b>
            <small className="muted">{ar ? LABELS[b].hint.ar : LABELS[b].hint.en}</small>
          </button>
        ))}
      </div>
      {live.taskBrain === 'route' ? (
        <div className="grid-2">
          <label className="field">{ar ? 'المزوّد' : 'Provider'}
            <select dir="ltr" value={live.taskRoute.providerId} onChange={(e) => set({ taskRoute: { providerId: e.target.value, model: '' } })}>
              <option value="">—</option>
              {PROVIDER_CATALOG.filter((p) => p.id !== 'reflex').map((p) => <option key={p.id} value={p.id}>{p.nameEn}</option>)}
            </select>
          </label>
          <label className="field">{ar ? 'النموذج' : 'Model'}
            <DraftField value={live.taskRoute.model} onCommit={(model) => set({ taskRoute: { ...live.taskRoute, model } })} />
          </label>
        </div>
      ) : null}
      {missingKey ? <p className="warn-box">{ar ? `لا يوجد مفتاح للمزوّد «${live.taskRoute.providerId}». أضفه من صفحة النماذج.` : `No key for “${live.taskRoute.providerId}”. Add it on the Models page.`}</p> : null}
    </Panel>
  );
}
