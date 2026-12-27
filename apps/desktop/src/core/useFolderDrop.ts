/**
 * إفلات مجلد (مشروع) أو صور (مرفقات) على النافذة. يعتمد على حدث السحب والإفلات الأصلي في تاوري
 * (المسار الحقيقي على القرص)، ولا يعمل في المتصفح العادي فيتجاهله بهدوء.
 */

import { useEffect, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';

export function useFolderDrop(onDrop: (paths: string[]) => void): boolean {
  const [hovering, setHovering] = useState(false);
  useEffect(() => {
    let stop: (() => void) | undefined;
    let alive = true;
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          const { type } = event.payload;
          if (type === 'enter' || type === 'over') setHovering(true);
          else setHovering(false);
          if (type === 'drop' && 'paths' in event.payload && event.payload.paths.length > 0) onDrop(event.payload.paths);
        })
        .then((unlisten) => {
          if (alive) stop = unlisten;
          else unlisten();
        })
        .catch(() => undefined);
    } catch {
      // خارج تاوري (المعاينة في المتصفح): لا يوجد حدث إفلات أصلي
    }
    return () => {
      alive = false;
      stop?.();
    };
  }, [onDrop]);
  return hovering;
}
