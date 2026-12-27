/** تشغيل مقطع واحد في كل مرة لصفحة أو لوحة، ويتوقف عند مغادرتها. */

import { useCallback, useEffect, useRef, useState } from 'react';

export function useClip(onError: (message: string) => void) {
  const [playing, setPlaying] = useState('');
  const current = useRef<HTMLAudioElement | null>(null);
  const turn = useRef(0);
  const stop = useCallback(() => {
    turn.current += 1;
    current.current?.pause();
    current.current = null;
    setPlaying('');
  }, []);
  useEffect(() => stop, [stop]);
  const play = useCallback(async (id: string, load: () => Promise<HTMLAudioElement> | HTMLAudioElement) => {
    stop();
    const mine = turn.current;
    setPlaying(id);
    try {
      const audio = await load();
      // ضُغط زر آخر أو غودرت الصفحة أثناء التحميل
      if (mine !== turn.current) return;
      current.current = audio;
      audio.addEventListener('ended', () => { if (mine === turn.current) setPlaying(''); });
      await audio.play();
    } catch (err) {
      if (mine !== turn.current) return;
      setPlaying('');
      onError(err instanceof Error ? err.message : String(err));
    }
  }, [onError, stop]);
  return { playing, play };
}
