import { mount } from 'svelte';
import App from './App.svelte';
import Strip from './parts/Strip.svelte';
import './app.css';
import './corner.css';
import './lib/os';
import { installWarmTips } from './lib/cone';
import { installPress } from './lib/press';

installPress();
installWarmTips();

// 桌面歌词是另一个小窗，用同一份界面
const strip = '__STRIP__' in window;
mount(strip ? Strip : App, { target: document.getElementById('app')! });
