import { QueryClientProvider } from '@tanstack/react-query';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { queryClient } from './api/queryClient';
import { ToastProvider } from './components/ui/toast/ToastProvider';
import { handOverPlacement } from './features/float/handOverPlacement';
import './styles/global.css';
import { ThemeProvider } from './theme/ThemeProvider';

// 发布版屏蔽网页默认右键菜单，更接近原生应用
if (import.meta.env.PROD) {
  document.addEventListener('contextmenu', (event) => event.preventDefault());
}

handOverPlacement();

createRoot(document.getElementById('root') as HTMLElement).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <ThemeProvider>
        <ToastProvider>
          <App />
        </ToastProvider>
      </ThemeProvider>
    </QueryClientProvider>
  </StrictMode>,
);
