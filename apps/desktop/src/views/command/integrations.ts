/**
 * حالة التكاملات بصدق: الخادم المحلي «متصل» فقط إذا كشفه فحص حقيقي (providers_detect)،
 * ومفتاح API المحفوظ يُعرض «مفتاح محفوظ» لا «متصل» لأن وجود المفتاح لا يثبت أن الخدمة تعمل.
 */

export type IntegrationState = 'online' | 'offline' | 'checking' | 'keySaved' | 'noKey' | 'enabled' | 'disabled';

export interface IntegrationRow {
  name: string;
  state: IntegrationState;
}

interface Inputs {
  telegramEnabled: boolean;
  keys: string[];
  /** معرّفات الخوادم المحلية التي ردّت فعلاً؛ null = الفحص لم ينتهِ بعد. */
  detected: string[] | null;
}

const LOCAL = [
  { id: 'ollama', name: 'Ollama' },
  { id: 'lmstudio', name: 'LM Studio' },
];

const APIS = [
  { key: 'anthropic', name: 'Claude API' },
  { key: 'openai', name: 'OpenAI API' },
  { key: 'deepseek', name: 'DeepSeek API' },
  { key: 'xai', name: 'Grok API' },
  { key: 'nous', name: 'Hermes API' },
];

export function integrationRows({ telegramEnabled, keys, detected }: Inputs): IntegrationRow[] {
  const telegram: IntegrationState = telegramEnabled && keys.includes('telegram') ? 'enabled' : 'disabled';
  const local = LOCAL.map(({ id, name }) => ({
    name,
    state: (detected === null ? 'checking' : detected.includes(id) ? 'online' : 'offline') as IntegrationState,
  }));
  const apis = APIS.map(({ key, name }) => ({ name, state: (keys.includes(key) ? 'keySaved' : 'noKey') as IntegrationState }));
  return [{ name: 'Telegram', state: telegram }, ...local, ...apis];
}

/** العدد الذي يُعرض بجانب «متصل»: ما ثبت اتصاله فعلاً فقط. */
export function onlineCount(rows: IntegrationRow[]): number {
  return rows.filter((row) => row.state === 'online').length;
}
