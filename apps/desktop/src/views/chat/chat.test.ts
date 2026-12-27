import { describe, expect, it } from 'vitest';
import { folderName } from '../../core/useConversations';
import { groupConversations } from './ChatSidebar';
import { PROVIDER_CATALOG, providerName } from '../../shared';
import { describeWhen, scheduleOf } from '../RoutinesView';
import { statusOf } from '../tasks/status';

const head = (id: string, projectId: string | null) => ({ id, title: id, projectId, count: 0, updatedAt: '' });
const project = (id: string) => ({ id, name: id, path: `C:\\${id}`, exists: true, branch: '', dirty: null, note: '' });

describe('chat sidebar', () => {
  it('groups conversations by project and sends orphans to General', () => {
    const groups = groupConversations([head('a', 'p1'), head('b', null), head('c', 'gone')], [project('p1')], 'General');
    expect(groups.map((g) => [g.name, g.items.map((i) => i.id)])).toEqual([['p1', ['a']], ['General', ['b', 'c']]]);
  });

  it('names a project after its folder', () => {
    expect(folderName('C:\\Projects\\NETRON\\')).toBe('NETRON');
    expect(folderName('/home/me/app')).toBe('app');
  });
});

describe('provider names', () => {
  it('stay in English in Arabic, except the offline reflexes feature', () => {
    for (const p of PROVIDER_CATALOG.filter((x) => x.id !== 'reflex')) expect(providerName(p, 'ar')).toBe(p.nameEn);
    expect(providerName({ id: 'reflex', nameEn: 'Offline reflexes' }, 'ar')).not.toBe('Offline reflexes');
  });
});

describe('routines', () => {
  it('build the schedule format the core accepts', () => {
    expect(scheduleOf('daily', '08:30', 5)).toBe('daily 08:30');
    expect(scheduleOf('weekdays', '08:50', 5)).toBe('weekdays 08:50');
    expect(scheduleOf('every', '00:00', 29.6)).toBe('every 30m');
    expect(describeWhen('every 30m', 'en')).toBe('every 30 min');
    expect(describeWhen('weekdays 08:50', 'ar')).toBe('أيام العمل 08:50');
  });
});

describe('task board', () => {
  it('maps the legacy active status to doing (the core only knows doing)', () => {
    expect(statusOf({ id: '1', title: 'a', done: false, status: 'active' })).toBe('doing');
    expect(statusOf({ id: '2', title: 'b', done: false, status: 'doing' })).toBe('doing');
  });
});
