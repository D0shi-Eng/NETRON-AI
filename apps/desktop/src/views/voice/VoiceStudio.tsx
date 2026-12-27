/**
 * استوديو الصوت: اختيار محرك النطق وصوته مع معاينة فورية لكل صوت.
 * - إيدج العصبي: مجاني، أصوات سعودية/خليجية وبريطانية وأمريكية ومتعددة اللغات.
 * - OpenAI gpt-4o-mini-tts: الأكثر طبيعية، يقبل وصف النبرة (يتطلب مفتاح OpenAI).
 * - ElevenLabs: متعدد اللغات (يتطلب مفتاحاً).
 * - Google Gemini Live: محادثة صوتية مباشرة؛ عند اختياره هو وحده من يرد ويتكلم.
 * لكل محرك مدفوع مفتاح صوت منفصل داخل بطاقته (مستقل عن مفاتيح نماذج المهام).
 */

import { useEffect, useState } from 'react';
import { previewVoice, voiceGallery, type GalleryVoice } from '../../api';
import { t, type Lang } from '../../i18n';
import type { NetronSettings, TtsEngine } from '../../shared';
import { Icon, Panel } from '../../ui/primitives';
import { useClip } from '../../ui/useClip';
import { VOICE_LANGUAGES } from '../../languages';
import { ElevenPanel } from './ElevenPanel';
import { EngineKey } from './EngineKey';
import { LivePanel } from './LivePanel';
import type { LiveControl } from '../../core/useLive';

/** محركات صوت الرد. `account` = مفتاح الصوت الخاص، و`fallback` = مفتاح النماذج الاحتياطي. */
const ENGINES: { id: TtsEngine; label: string; tagKey: string; account?: string; fallback?: string[] }[] = [
  { id: 'gemini-live', label: 'Google Gemini Live', tagKey: 'liveTag', account: 'gemini-voice', fallback: ['gemini'] },
  { id: 'openai', label: 'OpenAI · gpt-4o-mini-tts', tagKey: 'mostNatural', account: 'openai-voice', fallback: ['openai'] },
  { id: 'elevenlabs', label: 'ElevenLabs', tagKey: 'premium', account: 'elevenlabs' },
  { id: 'edge', label: 'Edge Neural', tagKey: 'free' },
  { id: 'system', label: 'Windows SAPI', tagKey: 'offlineRobotic' },
];


export function VoiceStudio(props: { lang: Lang; name: string; settings: NetronSettings; keys: string[]; live: LiveControl; onKeys: (keys: string[]) => void; onSave: (next: NetronSettings) => void; onError: (message: string) => void }) {
  const { lang, settings, name } = props;
  const voice = settings.voice;
  const [gallery, setGallery] = useState<{ edge: GalleryVoice[]; openai: string[] }>({ edge: [], openai: [] });
  const { playing, play } = useClip(props.onError);
  // الرد قد يكون فارغاً (نواة قديمة أو خطأ): لا نثق بشكله
  useEffect(() => {
    void voiceGallery()
      .then((g) => setGallery({ edge: Array.isArray(g?.edge) ? g.edge : [], openai: Array.isArray(g?.openai) ? g.openai : [] }))
      .catch(() => undefined);
  }, []);
  const set = (part: Partial<NetronSettings['voice']>) => props.onSave({ ...settings, voice: { ...voice, ...part } });

  // المعاينة بعبارة بلغة الصوت نفسه (تختارها النواة)؛ OpenAI بلغة الصوت المختارة
  const preview = (engine: 'edge' | 'openai', id: string, text = '') => void play(id, () => previewVoice(engine, id, text));
  const choose = (engine: TtsEngine) => {
    // الانتقال من Gemini إلى محرك آخر يغلق جلسته: صوت واحد فقط
    if (voice.ttsEngine === 'gemini-live' && engine !== 'gemini-live' && props.live.running) void props.live.stop();
    set({ ttsEngine: engine });
  };

  // مجموعة لكل لغة من اللغات الإحدى عشرة؛ لغة الصوت المختارة أولاً
  const prefix = (id: string) => id.slice(0, 2);
  const seen = new Set<string>();
  const ordered = [voice.language, ...VOICE_LANGUAGES.map((l) => l.id)].filter((id) => !seen.has(prefix(id)) && seen.add(prefix(id)));
  const groups: { key: string; label: string; voices: GalleryVoice[] }[] = ordered
    .map((id) => {
      const language = VOICE_LANGUAGES.find((l) => prefix(l.id) === prefix(id));
      const label = prefix(id) === 'en' ? t(lang, 'englishVoices') : prefix(id) === 'ar' ? t(lang, 'arabicVoices') : (lang === 'ar' ? language?.labelAr : language?.labelEn) ?? id;
      return { key: prefix(id), label, voices: gallery.edge.filter((v) => prefix(v.locale) === prefix(id) && !v.multilingual) };
    })
    .filter((g) => g.voices.length > 0);
  groups.push({ key: 'multi', label: t(lang, 'multilingualVoices'), voices: gallery.edge.filter((v) => v.multilingual) });
  const sample = (VOICE_LANGUAGES.find((l) => l.id === voice.language) ?? VOICE_LANGUAGES[0]).id.startsWith('ar') ? `مرحباً، أنا ${name}. جاهز لخدمتك.` : '';

  return (
    <Panel title={t(lang, 'voiceStudio')} className="studio">
      <p className="muted small">{t(lang, 'studioSub')}</p>
      <div className="engine-tabs">
        {ENGINES.map((e) => (
          <div
            key={e.id}
            data-engine={e.id}
            className={`engine-tab ${voice.ttsEngine === e.id ? 'on' : ''}`}
          >
            <button className="engine-pick" aria-pressed={voice.ttsEngine === e.id} onClick={() => choose(e.id)}>
              <b>{e.label}</b>
              <span className={`tag ${e.id === 'system' ? 'warn' : 'ok'}`}>{t(lang, e.tagKey)}</span>
            </button>
            {e.account ? <EngineKey lang={lang} account={e.account} fallback={e.fallback} keys={props.keys} onKeys={props.onKeys} onError={props.onError} /> : null}
          </div>
        ))}
      </div>

      {voice.ttsEngine === 'gemini-live' ? <LivePanel lang={lang} settings={settings} live={props.live} onSave={props.onSave} /> : null}

      {voice.ttsEngine === 'edge' ? (
        <>
          <p className="muted small">{t(lang, 'autoVoiceHint')}</p>
          <div className="voice-auto">
            <button className={`voice-chip ${voice.edgeVoice === '' ? 'on' : ''}`} onClick={() => set({ edgeVoice: '' })}>
              <b>{t(lang, 'autoVoice')}</b><small>{t(lang, 'autoVoiceSub')}</small>
            </button>
          </div>
          {groups.map((group) => (
            <div key={group.key} className="voice-group">
              <h4>{group.label}</h4>
              <div className="voice-grid">
                {group.voices.map((v) => (
                  <div key={v.id} className={`voice-chip ${voice.edgeVoice === v.id ? 'on' : ''}`}>
                    <button className="vc-main" onClick={() => set({ edgeVoice: v.id, gender: v.gender as 'male' | 'female' })}>
                      <b>{v.label}</b>
                      <small dir="ltr">{v.locale} · {t(lang, v.gender)}</small>
                    </button>
                    <button className={`vc-play ${playing === v.id ? 'live' : ''}`} onClick={() => preview('edge', v.id)} aria-label={`${t(lang, 'previewVoice')}: ${v.label}`}>
                      <Icon name={playing === v.id ? 'wave' : 'send'} size={14} />
                    </button>
                  </div>
                ))}
              </div>
            </div>
          ))}
        </>
      ) : null}

      {voice.ttsEngine === 'openai' ? (
        <>
          <div className="voice-grid">
            {gallery.openai.map((id) => (
              <div key={id} className={`voice-chip ${voice.openaiVoice === id ? 'on' : ''}`}>
                <button className="vc-main" onClick={() => set({ openaiVoice: id })}><b>{id}</b><small>gpt-4o-mini-tts</small></button>
                <button className={`vc-play ${playing === id ? 'live' : ''}`} onClick={() => preview('openai', id, sample)} aria-label={`${t(lang, 'previewVoice')}: ${id}`}>
                  <Icon name={playing === id ? 'wave' : 'send'} size={14} />
                </button>
              </div>
            ))}
          </div>
          <label className="field">{t(lang, 'voiceStyle')}
            <textarea rows={2} value={voice.voiceStyle} onChange={(e) => set({ voiceStyle: e.target.value })} dir="ltr" />
          </label>
        </>
      ) : null}

      {voice.ttsEngine === 'elevenlabs' ? <ElevenPanel lang={lang} settings={settings} keys={props.keys} onKeys={props.onKeys} onSave={props.onSave} onError={props.onError} /> : null}

      {voice.ttsEngine === 'system' ? <p className="warn-box">{t(lang, 'sapiWarning')}</p> : null}

      {/* السرعة والطبقة يقرؤهما محرك Edge وحده */}
      {voice.ttsEngine === 'edge' ? <div className="grid-2">
        <label className="field">{t(lang, 'rate')} {voice.rate.toFixed(2)}
          <input type="range" min={0.7} max={1.4} step={0.05} value={voice.rate} onChange={(e) => set({ rate: Number(e.target.value) })} />
        </label>
        <label className="field">{t(lang, 'pitch')} {voice.pitch.toFixed(0)}
          <input type="range" min={-10} max={10} step={1} value={voice.pitch} onChange={(e) => set({ pitch: Number(e.target.value) })} />
        </label>
      </div> : null}
    </Panel>
  );
}
