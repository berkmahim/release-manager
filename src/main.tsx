import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/inter';
import '@fontsource-variable/manrope';
import App from './App';
import './styles.css';

const container = document.getElementById('root');
if (!container) throw new Error('Uygulama kök öğesi bulunamadı.');
createRoot(container).render(<StrictMode><App /></StrictMode>);
