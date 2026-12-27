import { describe, expect, it } from 'vitest';
import { parseBlocks, parseInline } from './markdown';

describe('parseInline', () => {
  it('يحوّل النص العريض والكود السطري ويُبقي الباقي نصاً', () => {
    expect(parseInline('اكتمل **الفحص** عبر `shell` الآن')).toEqual([
      { kind: 'text', text: 'اكتمل ' },
      { kind: 'bold', text: 'الفحص' },
      { kind: 'text', text: ' عبر ' },
      { kind: 'code', text: 'shell' },
      { kind: 'text', text: ' الآن' },
    ]);
  });

  it('النجمتان غير المغلقتين تبقيان كما هي', () => {
    expect(parseInline('a ** b')).toEqual([{ kind: 'text', text: 'a ** b' }]);
  });

  it('لا يُفسَّر HTML: يبقى نصاً حرفياً', () => {
    expect(parseInline('<img src=x onerror=alert(1)>')).toEqual([{ kind: 'text', text: '<img src=x onerror=alert(1)>' }]);
  });
});

describe('parseBlocks', () => {
  it('يجمع عناصر القوائم والفقرات وكتل الكود', () => {
    const text = 'ظهرت مشكلتان:\n- **تعارض IPv6**\n- مساحة C\n\n1. أولاً\n2. ثانياً\n```\nls -la\n```';
    expect(parseBlocks(text)).toEqual([
      { kind: 'para', text: 'ظهرت مشكلتان:' },
      { kind: 'list', ordered: false, items: ['**تعارض IPv6**', 'مساحة C'] },
      { kind: 'list', ordered: true, items: ['أولاً', 'ثانياً'] },
      { kind: 'code', text: 'ls -la' },
    ]);
  });

  it('النص العادي فقرة واحدة لكل سطر', () => {
    expect(parseBlocks('سطر\nسطر ثانٍ')).toEqual([{ kind: 'para', text: 'سطر' }, { kind: 'para', text: 'سطر ثانٍ' }]);
  });
});
