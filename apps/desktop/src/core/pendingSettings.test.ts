import { describe, expect, it, vi } from 'vitest';
import { PendingSettings } from './pendingSettings';

type S = { name: string };

describe('settings saver', () => {
  it('a reload never overwrites an edit that is still waiting to be saved', async () => {
    const save = vi.fn(async (v: S) => v);
    const saver = new PendingSettings<S>({ save, onRejected: () => undefined });
    const early = saver.mark();
    expect(saver.receive({ name: 'old' }, early)).toEqual({ name: 'old' });
    const mark = saver.mark();
    saver.queue({ name: 'typed' });
    expect(saver.receive({ name: 'old' }, mark)).toEqual({ name: 'typed' });
    await saver.flush();
    // القراءة بدأت قبل الحفظ ووصلت بعده
    expect(saver.receive({ name: 'old' }, mark)).toEqual({ name: 'typed' });
    expect(saver.receive({ name: 'normalised' }, saver.mark())).toEqual({ name: 'normalised' });
    expect(save).toHaveBeenCalledTimes(1);
  });

  it('restores the saved settings and reports why when a save is refused', async () => {
    const onRejected = vi.fn();
    const saver = new PendingSettings<S>({ save: () => Promise.reject('Declined'), onRejected });
    saver.receive({ name: 'saved' }, saver.mark());
    saver.queue({ name: 'bad' });
    await saver.flush();
    expect(onRejected).toHaveBeenCalledWith({ name: 'saved' }, 'Declined');
    expect(saver.receive({ name: 'saved' }, saver.mark())).toEqual({ name: 'saved' });
  });

  it('saves one at a time and ends with the latest value', async () => {
    const seen: string[] = [];
    let open = 0;
    const saver = new PendingSettings<S>({
      save: async (v) => { expect(++open).toBe(1); await Promise.resolve(); seen.push(v.name); open -= 1; return v; },
      onRejected: () => undefined,
    });
    saver.queue({ name: 'a' });
    const first = saver.flush();
    saver.queue({ name: 'b' });
    await Promise.all([first, saver.flush()]);
    expect(seen).toEqual(['a', 'b']);
  });
});
