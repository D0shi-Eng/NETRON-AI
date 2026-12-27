/** هل يرى المستخدم النافذة الآن؟ من المتصفح (document.hidden) ومن النواة عند التصغير أو الإخفاء إلى الصينية. */

import { useEffect, useState } from 'react';
import { onWindowVisible } from '../api';

export function useVisible(): boolean {
  const [shown, setShown] = useState(true);
  const [hidden, setHidden] = useState(document.hidden);
  useEffect(() => {
    let stop: (() => void) | undefined;
    let alive = true;
    void onWindowVisible(setShown).then((fn) => { if (alive) stop = fn; else fn(); });
    const onChange = () => setHidden(document.hidden);
    document.addEventListener('visibilitychange', onChange);
    return () => {
      alive = false;
      stop?.();
      document.removeEventListener('visibilitychange', onChange);
    };
  }, []);
  return shown && !hidden;
}
