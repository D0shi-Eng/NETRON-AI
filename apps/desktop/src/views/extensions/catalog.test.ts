import { describe, expect, it } from 'vitest';
import { CATEGORIES, EXTENSIONS, catalogCounts, extDesc, extName, extensionView, matchesQuery } from './catalog';
import { matchesAccount } from './ExtensionsView';

describe('extensions catalog', () => {
  it('has unique ids and complete text in both languages', () => {
    expect(new Set(EXTENSIONS.map((e) => e.id)).size).toBe(EXTENSIONS.length);
    for (const e of EXTENSIONS) {
      expect(e.name && e.desc && e.descEn, e.id).toBeTruthy();
      // لا نص عربي يظهر في الواجهة الإنجليزية
      expect(`${extName(e, 'en')} ${extDesc(e, 'en')}`, e.id).not.toMatch(/[\u0600-\u06FF]/);
    }
  });

  it('uses only known categories and honest statuses', () => {
    const cats = new Set(CATEGORIES.map((c) => c.id));
    for (const e of EXTENSIONS) {
      expect(cats.has(e.category)).toBe(true);
      expect(['ready', 'email', 'mcp', 'planned']).toContain(e.status);
      // كل إضافة MCP لها رابط https منشور؛ وغيرها بلا رابط
      if (e.status === 'mcp') expect(e.mcp?.startsWith('https://')).toBe(true);
      else expect(e.mcp).toBeUndefined();
    }
    // لا رابطان لخادم واحد تحت اسمين
    const urls = EXTENSIONS.filter((e) => e.mcp).map((e) => e.mcp);
    expect(new Set(urls).size).toBe(urls.length);
  });

  it('counts only built-in and actually linked extensions as available', () => {
    const of = (status: string) => EXTENSIONS.filter((e) => e.status === status).length;
    const none = catalogCounts(EXTENSIONS, new Set());
    expect(none).toEqual({ available: of('ready'), verify: of('mcp') + of('email'), unavailable: of('planned') });
    expect(catalogCounts(EXTENSIONS, new Set(['notion', 'gmail']))).toEqual({ ...none, available: none.available + 2, verify: none.verify - 2 });
    const planned = EXTENSIONS.find((e) => e.status === 'planned')!;
    expect(extensionView(planned, new Set([planned.id]))).toBe('unavailable');
  });

  it('finds an extension by either language', () => {
    const stripe = EXTENSIONS.find((e) => e.id === 'stripe')!;
    expect(matchesQuery(stripe, 'payments')).toBe(true);
    expect(matchesQuery(stripe, 'المدفوعات')).toBe(true);
    expect(matchesQuery(stripe, 'zzz')).toBe(false);
  });

  it('shows a connected account under the right card', () => {
    const gmail = EXTENSIONS.find((e) => e.name === 'Gmail')!;
    const outlook = EXTENSIONS.find((e) => e.name === 'Outlook Mail')!;
    const ms = { id: 'ms-a', kind: 'microsoft' as const, address: 'a@example.com', host: '', port: 0, clientId: 'x' };
    const g = { id: 'imap-b', kind: 'imap' as const, address: 'b@gmail.com', host: 'imap.gmail.com', port: 993, clientId: '' };
    expect(matchesAccount(outlook, ms)).toBe(true);
    expect(matchesAccount(gmail, ms)).toBe(false);
    expect(matchesAccount(gmail, g)).toBe(true);
  });
});

import { slug, splitArgs } from './McpConnect';

describe('custom MCP server input', () => {
  it('splits a command line with quotes and builds a safe id', () => {
    expect(splitArgs('npx -y @scope/server "C:\My Docs"')).toEqual(['npx', '-y', '@scope/server', 'C:\My Docs']);
    expect(slug('My Server!')).toBe('my-server');
  });
});
