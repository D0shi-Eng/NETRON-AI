/**
 * أنواع وإعدادات مشتركة بين نواة نترون وواجهة العرض.
 * لا تستورد هذه الوحدة أي واجهة خاصة بنظام التشغيل حتى تبقى صالحة للمتصفح.
 */

/** رقم الإصدار من package.json (يُحقن وقت البناء). */
export const VERSION = __APP_VERSION__;

export const PROVIDER_CATALOG = [
  { id: 'ollama', kind: 'local' as const, nameEn: 'Ollama', key: '' },
  { id: 'lmstudio', kind: 'local' as const, nameEn: 'LM Studio', key: '' },
  { id: 'llamacpp', kind: 'local' as const, nameEn: 'llama.cpp', key: '' },
  { id: 'anthropic', kind: 'cloud' as const, nameEn: 'Anthropic', key: 'anthropic' },
  { id: 'openai', kind: 'cloud' as const, nameEn: 'OpenAI', key: 'openai' },
  { id: 'gemini', kind: 'cloud' as const, nameEn: 'Google Gemini', key: 'gemini' },
  { id: 'deepseek', kind: 'cloud' as const, nameEn: 'DeepSeek', key: 'deepseek' },
  { id: 'xai', kind: 'cloud' as const, nameEn: 'xAI Grok', key: 'xai' },
  { id: 'groq', kind: 'cloud' as const, nameEn: 'Groq', key: 'groq' },
  { id: 'openrouter', kind: 'cloud' as const, nameEn: 'OpenRouter', key: 'openrouter' },
  { id: 'nous', kind: 'cloud' as const, nameEn: 'Nous Hermes', key: 'nous' },
  { id: 'compatible', kind: 'cloud' as const, nameEn: 'OpenAI-compatible', key: 'compatible' },
  { id: 'cli-claude', kind: 'cli' as const, nameEn: 'Claude Code (CLI)', key: '', cli: 'claude' },
  { id: 'cli-codex', kind: 'cli' as const, nameEn: 'Codex CLI (ChatGPT)', key: '', cli: 'codex' },
  { id: 'cli-gemini', kind: 'cli' as const, nameEn: 'Gemini CLI', key: '', cli: 'gemini' },
  { id: 'cli-hermes', kind: 'cli' as const, nameEn: 'Hermes Agent (CLI)', key: '', cli: 'hermes' },
  { id: 'reflex', kind: 'offline' as const, nameEn: 'Offline reflexes', key: '' },
];

/**
 * اسم المزوّد للعرض: أسماء المزوّدين والنماذج علامات تجارية تبقى بالإنجليزية في كل اللغات.
 * الاستثناء الوحيد «ردود دون نموذج» لأنها ميزة داخلية لا علامة تجارية.
 */
export function providerName(provider: { id: string; nameEn: string }, lang: string): string {
  if (provider.id === 'reflex' && lang === 'ar') return 'ردود دون نموذج';
  return provider.nameEn;
}

export type UiLanguage = 'en' | 'ar';

export type AddressMode = 'name' | 'title' | 'formal' | 'none';

export type Formality = 'casual' | 'professional' | 'formal';

export type ThemeId = 'jarvis' | 'gold' | 'custom';

export type VoiceLanguageId =
  | 'ar-SA'
  | 'en-US'
  | 'en-GB'
  | 'de-DE'
  | 'fr-FR'
  | 'es-ES'
  | 'it-IT'
  | 'nl-NL'
  | 'zh-CN'
  | 'ja-JP'
  | 'ko-KR';

export type TtsEngine = 'gemini-live' | 'edge' | 'piper' | 'system' | 'openai' | 'elevenlabs';

/** التعرف المدمج في المتصفح لا يعمل داخل WebView2، فالقيمة القديمة browser تتحول إلى whisper. */
export type SttEngine = 'whisper' | 'openai' | 'deepgram';

export type PolicyDecision = 'allow' | 'ask' | 'deny';

/** عقل المهام الذي يفوّض إليه النموذج الصوتي. */
export const TASK_BRAINS = ['none', 'claude-cli', 'codex-cli', 'hermes', 'provider', 'route'] as const;
export type TaskBrain = (typeof TASK_BRAINS)[number];

export interface LiveVoice {
  geminiModel: string;
  geminiVoice: string;
  taskBrain: TaskBrain;
  /** عند taskBrain = route: مزوّد ونموذج المهام (مستقلان عن الصوت والمحادثة). */
  taskRoute: { providerId: string; model: string };
}

export interface RouteChoice {
  providerId: string;
  model: string;
}

export interface NetronSettings {
  general: {
    assistantName: string;
    userName: string;
    userTitle: string;
    weatherPlace: string;
    addressMode: AddressMode;
    formality: Formality;
    persona: string;
    language: UiLanguage;
    /** لغات الرد المسموحة (الأولى افتراضية). النموذج لا يرد بغيرها. */
    replyLanguages: string[];
  };
  appearance: {
    theme: ThemeId;
    accent: string;
    accent2: string;
    bloom: number;
    scanlines: boolean;
    particles: boolean;
    reducedMotion: boolean;
  };
  voice: {
    language: VoiceLanguageId;
    gender: 'female' | 'male';
    ttsEngine: TtsEngine;
    edgeVoice: string;
    /** معرّف صوت ElevenLabs. */
    elevenVoiceId: string;
    /** eleven_flash_v2_5 | eleven_multilingual_v2 */
    elevenModel: string;
    rate: number;
    pitch: number;
    sttEngine: SttEngine;
    whisperCommand: string;
    piperCommand: string;
    openaiVoice: string;
    voiceStyle: string;
  };
  live: LiveVoice;
  wake: {
    wakeWord: boolean;
    extraPhrases: string[];
    doubleClap: boolean;
    hotkey: string;
    clapSensitivity: number;
    autostart: boolean;
  };
  providers: {
    active: RouteChoice;
    ollamaUrl: string;
    lmStudioUrl: string;
    nousBaseUrl: string;
    compatibleBaseUrl: string;
    compatibleName: string;
    llamaUrl: string;
    scanLan: boolean;
  };
  agents: {
    maxSteps: number;
    temperature: number;
    toolPolicy: Record<string, PolicyDecision | 'default'>;
    allowDangerousShell: boolean;
    workspaceOnly: boolean;
    swarmEnabled: boolean;
    swarmMaxConcurrent: number;
    swarmWorkerSteps: number;
    swarmStallSecs: number;
  };
  memory: {
    enabled: boolean;
    autoInject: boolean;
    maxInjected: number;
    useModelJudge: boolean;
  };
  integrations: {
    telegramEnabled: boolean;
    telegramAllowedUserIds: number[];
  };
  privacy: {
    storeTranscripts: boolean;
    mode: 'strict' | 'guarded' | 'relaxed';
  };
}

export function defaultSettings(): NetronSettings {
  return {
    general: {
      assistantName: 'NETRON',
      userName: '',
      userTitle: '',
      weatherPlace: '',
      addressMode: 'name',
      formality: 'professional',
      persona:
        'Calm, precise, and quietly confident. Speak like a chief engineer who already checked the numbers. No flattery, no filler.',
      language: 'en',
      replyLanguages: ['ar', 'en'],
    },
    appearance: {
      theme: 'jarvis',
      accent: '#3ee0ff',
      accent2: '#ff7a18',
      bloom: 1.15,
      scanlines: true,
      particles: true,
      reducedMotion: false,
    },
    voice: {
      language: 'en-GB',
      gender: 'male',
      ttsEngine: 'edge',
      edgeVoice: '',
      elevenVoiceId: '',
      elevenModel: 'eleven_flash_v2_5',
      rate: 1,
      pitch: 0,
      sttEngine: 'whisper',
      whisperCommand: 'whisper',
      piperCommand: 'piper',
      openaiVoice: 'ash',
      voiceStyle: 'Calm, confident, warm AI assistant. Measured pace, crisp diction, subtle dry wit.',
    },
    live: {
      geminiModel: 'gemini-3.1-flash-live-preview',
      geminiVoice: 'Charon',
      taskBrain: 'none',
      taskRoute: { providerId: '', model: '' },
    },
    wake: {
      wakeWord: true,
      extraPhrases: [],
      doubleClap: true,
      hotkey: 'Ctrl+Shift+Space',
      clapSensitivity: 0.55,
      autostart: false,
    },
    providers: {
      active: { providerId: '', model: '' },
      ollamaUrl: 'http://127.0.0.1:11434',
      lmStudioUrl: 'http://127.0.0.1:1234/v1',
      nousBaseUrl: 'https://inference-api.nousresearch.com/v1',
      compatibleBaseUrl: '',
      compatibleName: 'Compatible',
      llamaUrl: 'http://127.0.0.1:8080/v1',
      scanLan: false,
    },
    agents: {
      maxSteps: 8,
      temperature: 0.4,
      toolPolicy: {},
      allowDangerousShell: false,
      workspaceOnly: false,
      swarmEnabled: true,
      swarmMaxConcurrent: 32,
      swarmWorkerSteps: 12,
      swarmStallSecs: 600,
    },
    memory: {
      enabled: true,
      autoInject: true,
      maxInjected: 5,
      useModelJudge: false,
    },
    integrations: {
      telegramEnabled: false,
      telegramAllowedUserIds: [],
    },
    privacy: {
      storeTranscripts: true,
      mode: 'guarded',
    },
  };
}

function isObj(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function str(value: unknown, fallback: string): string {
  return typeof value === 'string' ? value : fallback;
}

function bool(value: unknown, fallback: boolean): boolean {
  return typeof value === 'boolean' ? value : fallback;
}

function num(value: unknown, fallback: number, min: number, max: number): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], fallback: T): T {
  return typeof value === 'string' && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
}

function mergePolicy(input: unknown): Record<string, PolicyDecision | 'default'> {
  if (!isObj(input)) return {};
  const allowed = ['allow', 'ask', 'deny', 'default'] as const;
  const policy: Record<string, PolicyDecision | 'default'> = {};
  for (const [key, value] of Object.entries(input)) {
    if (!/^[a-z0-9_-]{1,40}$/i.test(key)) continue;
    policy[key] = oneOf(value, allowed, 'default');
  }
  return policy;
}

function mergeIds(input: unknown): number[] {
  if (!Array.isArray(input)) return [];
  const ids = new Set<number>();
  for (const value of input) {
    const n = typeof value === 'number' ? value : Number(value);
    if (Number.isInteger(n) && n > 0) ids.add(n);
  }
  return [...ids].slice(0, 64);
}

/** يدمج ملفاً ناقصاً أو قديماً مع القيم الافتراضية دون إسقاط حقول جديدة. */
export function mergeSettings(input: unknown): NetronSettings {
  const defaults = defaultSettings();
  const src = isObj(input) ? input : {};
  const general = isObj(src.general) ? src.general : {};
  const appearance = isObj(src.appearance) ? src.appearance : {};
  const voice = isObj(src.voice) ? src.voice : {};
  const wake = isObj(src.wake) ? src.wake : {};
  const live = isObj(src.live) ? src.live : {};
  const providers = isObj(src.providers) ? src.providers : {};
  const active = isObj(providers.active) ? providers.active : {};
  const agents = isObj(src.agents) ? src.agents : {};
  const memory = isObj(src.memory) ? src.memory : {};
  const integrations = isObj(src.integrations) ? src.integrations : {};
  const privacy = isObj(src.privacy) ? src.privacy : {};
  const languages: VoiceLanguageId[] = [
    'ar-SA',
    'en-US',
    'en-GB',
    'de-DE',
    'fr-FR',
    'es-ES',
    'it-IT',
    'nl-NL',
    'zh-CN',
    'ja-JP',
    'ko-KR',
  ];

  return {
    general: {
      assistantName: str(general.assistantName, defaults.general.assistantName).trim().slice(0, 40) || 'NETRON',
      userName: str(general.userName, '').trim().slice(0, 80),
      userTitle: str(general.userTitle, '').trim().slice(0, 80),
      weatherPlace: str(general.weatherPlace, '').trim().slice(0, 80),
      addressMode: oneOf(general.addressMode, ['name', 'title', 'formal', 'none'] as const, 'name'),
      formality: oneOf(general.formality, ['casual', 'professional', 'formal'] as const, 'professional'),
      persona: str(general.persona, defaults.general.persona).slice(0, 2000),
      language: oneOf(general.language, ['en', 'ar'] as const, 'en'),
      replyLanguages: cleanReplyLanguages(general.replyLanguages),
    },
    appearance: {
      theme: oneOf(appearance.theme, ['jarvis', 'gold', 'custom'] as const, 'jarvis'),
      accent: normalizeHex(str(appearance.accent, defaults.appearance.accent), defaults.appearance.accent),
      accent2: normalizeHex(str(appearance.accent2, defaults.appearance.accent2), defaults.appearance.accent2),
      bloom: num(appearance.bloom, defaults.appearance.bloom, 0, 2.5),
      scanlines: bool(appearance.scanlines, true),
      particles: bool(appearance.particles, true),
      reducedMotion: bool(appearance.reducedMotion, false),
    },
    voice: {
      language: oneOf(voice.language, languages, 'en-GB'),
      gender: oneOf(voice.gender, ['female', 'male'] as const, 'male'),
      ttsEngine: oneOf(voice.ttsEngine, ['gemini-live', 'edge', 'piper', 'system', 'openai', 'elevenlabs'] as const, 'edge'),
      edgeVoice: str(voice.edgeVoice, '').trim().slice(0, 80),
      elevenVoiceId: str(voice.elevenVoiceId, '').trim().replace(/[^A-Za-z0-9]/g, '').slice(0, 64),
      elevenModel: ['eleven_flash_v2_5', 'eleven_multilingual_v2', 'eleven_turbo_v2_5', 'eleven_v3'].includes(str(voice.elevenModel, '')) ? str(voice.elevenModel, '') : 'eleven_flash_v2_5',
      rate: num(voice.rate, 1, 0.5, 1.6),
      pitch: num(voice.pitch, 0, -20, 20),
      sttEngine: oneOf(voice.sttEngine, ['whisper', 'openai', 'deepgram'] as const, 'whisper'),
      whisperCommand: str(voice.whisperCommand, 'whisper').trim().slice(0, 120) || 'whisper',
      piperCommand: str(voice.piperCommand, 'piper').trim().slice(0, 120) || 'piper',
      openaiVoice: str(voice.openaiVoice, 'ash').trim().slice(0, 40) || 'ash',
      voiceStyle: str(voice.voiceStyle, '').slice(0, 400),
    },
    live: {
      geminiModel: str(live.geminiModel, defaults.live.geminiModel).trim().slice(0, 80) || defaults.live.geminiModel,
      geminiVoice: str(live.geminiVoice, defaults.live.geminiVoice).trim().slice(0, 40) || defaults.live.geminiVoice,
      taskBrain: oneOf(live.taskBrain, TASK_BRAINS, 'none'),
      taskRoute: {
        providerId: str((live.taskRoute as Record<string, unknown> | undefined)?.providerId, '').trim().slice(0, 60),
        model: str((live.taskRoute as Record<string, unknown> | undefined)?.model, '').trim().slice(0, 120),
      },
    },
    wake: {
      wakeWord: bool(wake.wakeWord, true),
      extraPhrases: Array.isArray(wake.extraPhrases)
        ? wake.extraPhrases.filter((item): item is string => typeof item === 'string').map((item) => item.trim()).filter(Boolean).slice(0, 12)
        : [],
      doubleClap: bool(wake.doubleClap, true),
      hotkey: str(wake.hotkey, defaults.wake.hotkey).slice(0, 40) || defaults.wake.hotkey,
      clapSensitivity: num(wake.clapSensitivity, 0.55, 0.05, 1),
      autostart: bool(wake.autostart, false),
    },
    providers: {
      active: {
        providerId: str(active.providerId, '').trim().slice(0, 60),
        model: str(active.model, '').trim().slice(0, 160),
      },
      ollamaUrl: str(providers.ollamaUrl, defaults.providers.ollamaUrl).trim(),
      lmStudioUrl: str(providers.lmStudioUrl, defaults.providers.lmStudioUrl).trim(),
      nousBaseUrl: str(providers.nousBaseUrl, defaults.providers.nousBaseUrl).trim(),
      compatibleBaseUrl: str(providers.compatibleBaseUrl, '').trim(),
      compatibleName: str(providers.compatibleName, 'Compatible').trim().slice(0, 40) || 'Compatible',
      llamaUrl: str(providers.llamaUrl, defaults.providers.llamaUrl).trim(),
      scanLan: bool(providers.scanLan, false),
    },
    agents: {
      maxSteps: Math.round(num(agents.maxSteps, 8, 1, 24)),
      temperature: num(agents.temperature, 0.4, 0, 2),
      toolPolicy: mergePolicy(agents.toolPolicy),
      allowDangerousShell: bool(agents.allowDangerousShell, false),
      workspaceOnly: bool(agents.workspaceOnly, false),
      swarmEnabled: bool(agents.swarmEnabled, true),
      swarmMaxConcurrent: Math.round(num(agents.swarmMaxConcurrent, 32, 0, 1000)),
      swarmWorkerSteps: Math.round(num(agents.swarmWorkerSteps, 12, 1, 48)),
      swarmStallSecs: Math.round(num(agents.swarmStallSecs, 600, 0, 86400)),
    },
    memory: {
      enabled: bool(memory.enabled, true),
      autoInject: bool(memory.autoInject, true),
      maxInjected: Math.round(num(memory.maxInjected, 5, 0, 8)),
      useModelJudge: bool(memory.useModelJudge, false),
    },
    integrations: {
      telegramEnabled: bool(integrations.telegramEnabled, false),
      telegramAllowedUserIds: mergeIds(integrations.telegramAllowedUserIds),
    },
    privacy: {
      storeTranscripts: bool(privacy.storeTranscripts, true),
      mode: privacy.mode === 'strict' || privacy.mode === 'relaxed' ? privacy.mode : 'guarded',
    },
  };
}

export function normalizeHex(value: string, fallback: string): string {
  const match = value.trim().match(/^#([0-9a-fA-F]{6})$/);
  return match ? `#${match[1].toLowerCase()}` : fallback;
}

export interface ThemeTokens {
  accent: string;
  accent2: string;
  bg: string;
  ink: string;
}

export function resolveTheme(settings: NetronSettings): ThemeTokens {
  if (settings.appearance.theme === 'gold') {
    return { accent: '#e6c36a', accent2: '#ffb703', bg: '#070502', ink: '#f6edd8' };
  }
  if (settings.appearance.theme === 'custom') {
    return {
      accent: settings.appearance.accent,
      accent2: settings.appearance.accent2,
      bg: '#03060c',
      ink: '#e7f6ff',
    };
  }
  return { accent: '#3ee0ff', accent2: '#ff7a18', bg: '#02040a', ink: '#e7f7ff' };
}

/**
 * اختيار نموذج من صفحة النماذج يجعله عقل المهام أيضاً (taskBrain = provider).
 * فلا يبقى عقل المهام على مزوّد سابق بعد اختيار غيره.
 * ما زال يمكن تخصيص عقل مختلف بعد ذلك من صفحة الصوت.
 */
export function chooseModel(settings: NetronSettings, providerId: string, model: string): NetronSettings {
  return {
    ...settings,
    providers: { ...settings.providers, active: { providerId, model } },
    live: { ...settings.live, taskBrain: 'provider' },
  };
}

/** لغات الرد المتاحة (مطابقة لـ language.rs في النواة). */
export const REPLY_LANGUAGES: { id: string; ar: string; en: string }[] = [
  { id: 'ar', ar: 'العربية', en: 'Arabic' },
  { id: 'en', ar: 'الإنجليزية', en: 'English' },
  { id: 'fr', ar: 'الفرنسية', en: 'French' },
  { id: 'es', ar: 'الإسبانية', en: 'Spanish' },
  { id: 'de', ar: 'الألمانية', en: 'German' },
  { id: 'it', ar: 'الإيطالية', en: 'Italian' },
  { id: 'nl', ar: 'الهولندية', en: 'Dutch' },
  { id: 'pt', ar: 'البرتغالية', en: 'Portuguese' },
  { id: 'tr', ar: 'التركية', en: 'Turkish' },
  { id: 'ur', ar: 'الأردية', en: 'Urdu' },
  { id: 'zh', ar: 'الصينية', en: 'Chinese' },
  { id: 'ja', ar: 'اليابانية', en: 'Japanese' },
  { id: 'ko', ar: 'الكورية', en: 'Korean' },
];

/** قائمة نظيفة بلا تكرار ولا رموز مجهولة؛ الفارغة تعود للعربية والإنجليزية. */
export function cleanReplyLanguages(value: unknown): string[] {
  const known = new Set(REPLY_LANGUAGES.map((l) => l.id));
  const list = Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string' && known.has(v)) : [];
  const unique = [...new Set(list)];
  return unique.length ? unique : ['ar', 'en'];
}

