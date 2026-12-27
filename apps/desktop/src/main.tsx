import { has3d } from './hud/renderer';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource/orbitron/500.css';
import '@fontsource/orbitron/700.css';
import '@fontsource/exo-2/500.css';
import '@fontsource/exo-2/600.css';
import '@fontsource/rajdhani/500.css';
import '@fontsource/rajdhani/600.css';
import '@fontsource/share-tech-mono/400.css';
import '@fontsource/ibm-plex-sans-arabic/400.css';
import '@fontsource/ibm-plex-sans-arabic/600.css';
import '@fontsource/noto-sans-arabic/400.css';
import { App } from './App';
import './styles.css';

async function start() {
  // بلا معالج رسوميات تُرسم الحركات الزخرفية على المعالج وتبطئ النموذج المحلي (قرابة نواتين)
  document.documentElement.classList.toggle('still', !has3d());
  // محاكي النواة للتطوير في المتصفح فقط؛ يُحذف من بناء الإنتاج
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    (await import('./dev/mockCore')).installMockCore();
  }
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void start();
